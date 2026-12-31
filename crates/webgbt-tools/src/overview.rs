use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use serde::Deserialize;
use serde_json::{Value, json};
use webgbt_core::Config;
use webgbt_core::budget;
use webgbt_core::redact;
use webgbt_core::tool::{Capability, Context, Need, Output, Plan, RunFuture, Shorten, Tool};
use webgbt_protocol::{ToolError, ToolSpec};

use crate::paths::{self, Place, is_sensitive};
use crate::read::{load, size, walk};
use crate::{blocking_failed, outline, parse, plan};

const MAX_FILES: usize = 50_000;
const TIME_LIMIT: Duration = Duration::from_secs(10);

/// One call that lets a new chat find its way around, and pick up where the last one stopped.
pub struct ProjectOverview;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    path: String,
}

impl Tool for ProjectOverview {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "project_overview".into(),
            version: 1,
            title: "Project overview".into(),
            description:
                "Start here. The layout of a folder, its languages, key files, recent changes, and the saved plan with what is still open."
                    .into(),
            input_schema: json!({
                "type": "object",
                "properties": { "path": { "type": "string", "description": "Folder name, like demo" } },
                "required": ["path"],
                "additionalProperties": false
            }),
            read_only: true,
            destructive: false,
        }
    }
    fn need(&self) -> Need {
        Need::Read
    }
    fn plan(&self, config: &Arc<Config>, args: Value) -> Result<Plan, ToolError> {
        let args: Args = parse(args)?;
        let place = paths::existing(config, &args.path)?;
        Ok(Plan {
            capability: Capability::Read { root: place.root.name.clone() },
            summary: format!("Look over {}", place.shown()),
            preview: String::new(),
            warnings: vec![],
            data: Box::new(place),
        })
    }
    fn run<'a>(&'a self, context: Context, plan: &'a Plan) -> RunFuture<'a> {
        let Some(place) = plan.data.downcast_ref::<Place>().cloned() else {
            return Box::pin(async { Err(blocking_failed()) });
        };
        Box::pin(async move { tokio::task::spawn_blocking(move || overview(&place, &context)).await.map_err(|_| blocking_failed())? })
    }
}

/// Files that say what a project is, most telling first.
fn key_file(relative: &Path) -> Option<usize> {
    const NAMES: &[&str] = &[
        "agents.md",
        "claude.md",
        "readme.md",
        "readme",
        "package.json",
        "cargo.toml",
        "pyproject.toml",
        "go.mod",
        "pom.xml",
        "build.gradle",
        "build.gradle.kts",
        "composer.json",
        "gemfile",
        "requirements.txt",
        "cmakelists.txt",
        "makefile",
        "docker-compose.yml",
        "dockerfile",
        "contributing.md",
        "architecture.md",
        "tsconfig.json",
    ];
    let name = relative.file_name()?.to_string_lossy().to_lowercase();
    (relative.components().count() <= 2).then(|| NAMES.iter().position(|n| *n == name))?
}

fn overview(place: &Place, context: &Context) -> Result<Output, ToolError> {
    let dir = place.open_root()?;
    let start = place.absolute();
    let mut folders: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    let mut kinds: BTreeMap<String, (usize, u64)> = BTreeMap::new();
    let mut recent: Vec<(SystemTime, String)> = Vec::new();
    let mut keys: Vec<(usize, usize, std::path::PathBuf)> = Vec::new();
    let mut count = 0;
    let begun = Instant::now();
    let mut stopped = false;
    for entry in walk(&start, None, &context.config).flatten() {
        if context.cancel.is_cancelled() || count == MAX_FILES || begun.elapsed() > TIME_LIMIT {
            stopped = true;
            break;
        }
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(&start) else { continue };
        if is_sensitive(relative) {
            continue;
        }
        let Ok(metadata) = entry.metadata() else { continue };
        count += 1;
        let parts: Vec<String> = relative.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let folder = if parts.len() > 1 { format!("{}/", parts[..parts.len().min(3) - 1].join("/")) } else { "(top)".into() };
        let slot = folders.entry(folder).or_default();
        *slot = (slot.0 + 1, slot.1 + metadata.len());
        if outline::supported(relative) {
            let kind = relative.extension().unwrap_or_default().to_string_lossy().to_lowercase();
            let slot = kinds.entry(kind).or_default();
            *slot = (slot.0 + 1, slot.1 + metadata.len());
        }
        if let Some(rank) = key_file(relative) {
            keys.push((parts.len(), rank, relative.to_path_buf()));
        }
        if let Ok(time) = metadata.modified() {
            recent.push((time, parts.join("/")));
        }
    }

    let mut out = format!("{}: {count} files{}\n", place.shown(), if stopped { " (counting stopped there)" } else { "" });
    let mut kinds: Vec<_> = kinds.into_iter().collect();
    kinds.sort_by_key(|(_, (_, bytes))| std::cmp::Reverse(*bytes));
    let kinds: Vec<String> = kinds.iter().take(8).map(|(kind, (files, bytes))| format!("{kind} {files} ({})", size(*bytes))).collect();
    if !kinds.is_empty() {
        out.push_str(&format!("Languages: {}\n", kinds.join(", ")));
    }

    if plan::folder_of(place).is_some() {
        out.push_str(&match plan::load(&context.state, place) {
            Some(plan) => format!("\n## Saved plan\n{}", plan.render(true)),
            None => "\nNo saved plan. For work with several steps, save one with update_plan.\n".into(),
        });
    }

    out.push_str("\n## Folders\n");
    let mut folders: Vec<_> = folders.into_iter().collect();
    let hidden = folders.len().saturating_sub(40);
    if hidden > 0 {
        folders.sort_by_key(|(_, (files, _))| std::cmp::Reverse(*files));
        folders.truncate(40);
        folders.sort();
    }
    for (folder, (files, bytes)) in folders {
        out.push_str(&format!("{folder}  {files} files, {}\n", size(bytes)));
    }
    if hidden > 0 {
        out.push_str(&format!("[{hidden} smaller folders left out]\n"));
    }

    recent.sort_by(|a, b| b.cmp(a));
    out.push_str("\n## Changed most recently\n");
    for (_, name) in recent.iter().take(8) {
        out.push_str(&format!("{name}\n"));
    }

    keys.sort();
    let mut redactions = 0;
    for (_, _, relative) in keys.iter().take(4) {
        let left = (context.config.limits.reply_bytes / 2).saturating_sub(out.len());
        if left < 500 {
            break;
        }
        let file = Place { root: place.root.clone(), real: place.real.join(relative) };
        let Ok((text, _)) = load(&dir, &file) else { continue };
        let (clean, _) = redact::redact(&text);
        let page = budget::page(&clean, 1, 40, left.min(1800));
        redactions += page.text.matches("[redacted:").count() as u32;
        out.push_str(&format!("\n## {}\n{}", file.shown(), page.text));
        if page.next_line.is_some() {
            out.push_str("[…]\n");
        }
    }
    Ok(Output { ok: true, text: out, shorten: Shorten::Fits, truncated: false, redactions })
}
