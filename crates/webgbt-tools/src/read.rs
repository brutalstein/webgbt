use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use cap_std::fs::Dir;
use serde::Deserialize;
use serde_json::{Value, json};
use webgbt_core::tool::{Capability, Context, Need, Output, Plan, RunFuture, Shorten, Tool};
use webgbt_core::{Config, budget, redact, sha256_hex};
use webgbt_protocol::{ErrorCode, ToolError, ToolSpec};

use crate::paths::{self, Place, explain, is_sensitive};
use crate::{blocking_failed, outline, parse};

/// Larger files are for search and commands, not for a chat.
const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MAX_ENTRIES: usize = 300;
const MAX_DEPTH: usize = 4;
const MAX_FILES: usize = 20;

fn read_spec(name: &str, title: &str, description: &str, properties: Value, required: Value) -> ToolSpec {
    ToolSpec {
        name: name.into(),
        version: 1,
        title: title.into(),
        description: description.into(),
        input_schema: json!({ "type": "object", "properties": properties, "required": required, "additionalProperties": false }),
        read_only: true,
        destructive: false,
    }
}

/// Text of a file with secrets removed, or why it cannot be shown.
pub fn load(dir: &Dir, place: &Place) -> Result<(String, String), ToolError> {
    let refuse = |code, text: &str| Err(ToolError::new(code, format!("{} {text}", place.shown())));
    // Windows cannot open a folder like a file, and would only say "access denied".
    if place.real.as_os_str().is_empty() || dir.metadata(&place.real).is_ok_and(|m| m.is_dir()) {
        return refuse(ErrorCode::InvalidArguments, "is a folder. Use list_dir.");
    }
    let file = dir.open(&place.real).map_err(|e| explain(&e, &place.root, &place.real))?;
    let metadata = file.metadata().map_err(|e| explain(&e, &place.root, &place.real))?;
    if !metadata.is_file() {
        return refuse(ErrorCode::InvalidArguments, "is not an ordinary file.");
    }
    if metadata.len() > MAX_FILE_BYTES {
        return refuse(ErrorCode::TooLarge, "is larger than 8 MB. Use search to find the part you need.");
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes).map_err(|e| explain(&e, &place.root, &place.real))?;
    if bytes.len() as u64 > MAX_FILE_BYTES {
        return refuse(ErrorCode::TooLarge, "is larger than 8 MB.");
    }
    let hash = sha256_hex(&bytes);
    match String::from_utf8(bytes) {
        Ok(text) if !text.contains('\0') => Ok((text, hash)),
        _ => refuse(ErrorCode::InvalidArguments, "is not UTF-8 text."),
    }
}

// ---- read_file ----

pub struct ReadFile;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReadArgs {
    path: String,
    #[serde(default)]
    start_line: usize,
    max_lines: Option<usize>,
    #[serde(default)]
    outline: bool,
    #[serde(default)]
    also: Vec<String>,
}

#[derive(Clone)]
struct ReadPlan {
    places: Vec<Place>,
    start: usize,
    max: usize,
    outline: bool,
}

impl Tool for ReadFile {
    fn spec(&self) -> ToolSpec {
        read_spec(
            "read_file",
            "Read a file",
            "Read a text file or some lines of it. For a long file, take the outline first and then only the lines you need.",
            json!({
                "path": { "type": "string", "description": "Starts with the folder name, like demo/src/main.rs" },
                "start_line": { "type": "integer", "minimum": 1 },
                "max_lines": { "type": "integer", "minimum": 1 },
                "outline": { "type": "boolean", "description": "Only the declarations, with line numbers" },
                "also": { "type": "array", "items": { "type": "string" }, "description": "More files of the same folder to read in this call" }
            }),
            json!(["path"]),
        )
    }
    fn need(&self) -> Need {
        Need::Read
    }
    fn plan(&self, config: &Arc<Config>, args: Value) -> Result<Plan, ToolError> {
        let args: ReadArgs = parse(args)?;
        let place = paths::existing(config, &args.path)?;
        let root = place.root.name.clone();
        let mut places = vec![place];
        if args.also.len() > MAX_FILES {
            return Err(ToolError::new(ErrorCode::InvalidArguments, format!("At most {MAX_FILES} more files in one call.")));
        }
        for path in &args.also {
            let place = paths::existing(config, path)?;
            if place.root.name != root {
                return Err(ToolError::new(ErrorCode::InvalidArguments, "Files of different folders need separate calls."));
            }
            places.push(place);
        }
        let names: Vec<String> = places.iter().map(Place::shown).collect();
        Ok(Plan {
            capability: Capability::Read { root },
            summary: format!("Read {}", names.join(", ")),
            preview: String::new(),
            warnings: vec![],
            data: Box::new(ReadPlan {
                places,
                start: args.start_line.max(1),
                max: args.max_lines.unwrap_or(usize::MAX),
                outline: args.outline,
            }),
        })
    }
    fn run<'a>(&'a self, context: Context, plan: &'a Plan) -> RunFuture<'a> {
        let Some(plan) = plan.data.downcast_ref::<ReadPlan>().cloned() else {
            return Box::pin(async { Err(blocking_failed()) });
        };
        Box::pin(async move {
            tokio::task::spawn_blocking(move || {
                let budget = context.config.limits.reply_bytes;
                if let [place] = plan.places.as_slice() {
                    return read_one(place, &plan, budget);
                }
                let mut all = Output { ok: true, text: String::new(), shorten: Shorten::Fits, truncated: false, redactions: 0 };
                for (index, place) in plan.places.iter().enumerate() {
                    // What short files leave over goes to the ones after them.
                    let share = budget.saturating_sub(all.text.len()) / (plan.places.len() - index);
                    all.text.push_str(&format!("==> {} <==\n", place.shown()));
                    match read_one(place, &plan, share.max(400)) {
                        Ok(one) => {
                            all.text.push_str(&one.text);
                            all.truncated |= one.truncated;
                            all.redactions += one.redactions;
                        }
                        Err(problem) => all.text.push_str(&format!("[{problem}]\n")),
                    }
                }
                Ok(all)
            })
            .await
            .map_err(|_| blocking_failed())?
        })
    }
}

fn read_one(place: &Place, plan: &ReadPlan, max_bytes: usize) -> Result<Output, ToolError> {
    let (text, _) = load(&place.open_root()?, place)?;
    // Clean the whole file first: a key may begin above the lines asked for.
    let (clean, _) = redact::redact(&text);
    if plan.outline {
        let (outline, truncated) = outline::outline(&clean, &place.real, max_bytes);
        return Ok(Output { ok: true, text: outline, shorten: Shorten::Fits, truncated, redactions: 0 });
    }
    let start = plan.start;
    let page = budget::page(&clean, start, plan.max, max_bytes);
    if start > page.total_lines.max(1) {
        return Err(ToolError::new(ErrorCode::InvalidArguments, format!("{} has {} lines.", place.shown(), page.total_lines)));
    }
    let last = page.next_line.map_or(page.total_lines, |next| next - 1);
    let shown = (last + 1).saturating_sub(start);
    let redactions = text.lines().zip(clean.lines()).skip(start - 1).take(shown).filter(|(a, b)| a != b).count();
    let mut out = page.text;
    if start > 1 || page.next_line.is_some() {
        let more = page.next_line.map(|n| format!(", continue with start_line={n}")).unwrap_or_default();
        out.push_str(&format!("[lines {start}-{last} of {}{more}]\n", page.total_lines));
    }
    if out.is_empty() {
        out.push_str("[empty file]\n");
    }
    Ok(Output { ok: true, text: out, shorten: Shorten::Fits, truncated: page.next_line.is_some(), redactions: redactions as u32 })
}

// ---- list_dir ----

pub struct ListDir;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ListArgs {
    #[serde(default)]
    path: String,
    #[serde(default)]
    depth: usize,
}

struct ListPlan {
    place: Option<Place>,
    depth: usize,
}

impl Tool for ListDir {
    fn spec(&self) -> ToolSpec {
        read_spec(
            "list_dir",
            "List a folder",
            "List files. With an empty path, list the opened folders. Files ignored by git are left out.",
            json!({
                "path": { "type": "string" },
                "depth": { "type": "integer", "minimum": 1, "maximum": MAX_DEPTH, "description": "Default 1" }
            }),
            json!([]),
        )
    }
    fn need(&self) -> Need {
        Need::Read
    }
    fn plan(&self, config: &Arc<Config>, args: Value) -> Result<Plan, ToolError> {
        let args: ListArgs = parse(args)?;
        let depth = args.depth.clamp(1, MAX_DEPTH);
        let top = matches!(args.path.trim(), "" | "." | "/");
        let place = if top { None } else { Some(paths::existing(config, &args.path)?) };
        let (capability, summary) = match &place {
            None => (Capability::ListRoots, "List the opened folders".to_string()),
            Some(place) => (Capability::Read { root: place.root.name.clone() }, format!("List {}", place.shown())),
        };
        Ok(Plan { capability, summary, preview: String::new(), warnings: vec![], data: Box::new(ListPlan { place, depth }) })
    }
    fn run<'a>(&'a self, context: Context, plan: &'a Plan) -> RunFuture<'a> {
        let Some(ListPlan { place, depth }) = plan.data.downcast_ref::<ListPlan>() else {
            return Box::pin(async { Err(blocking_failed()) });
        };
        let (place, depth) = (place.clone(), *depth);
        Box::pin(async move {
            tokio::task::spawn_blocking(move || match place {
                None => Ok(roots(&context.config)),
                Some(place) => list(&place, depth, &context),
            })
            .await
            .map_err(|_| blocking_failed())?
        })
    }
}

fn fits(text: String, truncated: bool) -> Output {
    Output { ok: true, text, shorten: Shorten::Fits, truncated, redactions: 0 }
}

fn roots(config: &Config) -> Output {
    if config.full_access {
        let mut text = String::from("Every drive is open for reading, editing and commands. Use ordinary full paths.\n");
        if let Some(home) = std::env::home_dir() {
            text.push_str(&format!("Home folder: {}\n", home.to_string_lossy().replace('\\', "/")));
        }
        for root in config.roots.iter().filter(|root| root.path.is_dir()) {
            let path = root.path.to_string_lossy().replace('\\', "/");
            if root.path.parent().is_none() {
                text.push_str(&format!("{path}\n"))
            } else {
                text.push_str(&format!("{}/  ({path})\n", root.name))
            }
        }
        return fits(text, false);
    }
    if config.roots.is_empty() {
        return fits("No folder is opened yet. The user can open one with `webgbt folder add`.\n".into(), false);
    }
    let lines = config.roots.iter().map(|root| {
        let mut can = vec!["read"];
        can.extend(root.write.then_some("edit"));
        can.extend(root.commands.then_some("run commands"));
        format!("{}/  ({})\n", root.name, can.join(", "))
    });
    fits(lines.collect(), false)
}

fn list(place: &Place, depth: usize, context: &Context) -> Result<Output, ToolError> {
    let dir = place.open_root()?;
    if !place.real.as_os_str().is_empty() && !dir.metadata(&place.real).is_ok_and(|m| m.is_dir()) {
        return Err(ToolError::new(ErrorCode::InvalidArguments, format!("{} is not a folder. Use read_file.", place.shown())));
    }
    let start = place.absolute();
    let (mut text, mut count, mut hidden) = (String::new(), 0, 0);
    for entry in walk(&start, Some(depth), &context.config) {
        if context.cancel.is_cancelled() {
            break;
        }
        let Ok(entry) = entry else { continue };
        let Ok(relative) = entry.path().strip_prefix(&start) else { continue };
        if relative.as_os_str().is_empty() {
            continue;
        }
        if is_sensitive(relative) {
            hidden += usize::from(entry.depth() == 1 || !is_sensitive(relative.parent().unwrap_or(Path::new(""))));
            continue;
        }
        if count == MAX_ENTRIES || text.len() > context.config.limits.reply_bytes {
            text.push_str(&format!("[more than {count} entries: list a subfolder or use a smaller depth]\n"));
            return Ok(fits(text, true));
        }
        count += 1;
        let name: Vec<_> = relative.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let kind = entry.file_type();
        let end = match kind {
            Some(k) if k.is_dir() => "/".to_string(),
            Some(k) if k.is_symlink() => " (link)".to_string(),
            _ => entry.metadata().map(|m| format!("  {}", size(m.len()))).unwrap_or_default(),
        };
        text.push_str(&format!("{}{end}\n", name.join("/")));
    }
    if hidden > 0 {
        text.push_str(&format!("[{hidden} entries that usually hold secrets are not shown]\n"));
    }
    if text.is_empty() {
        text.push_str("[empty folder]\n");
    }
    Ok(fits(text, false))
}

/// Walk without following links, in a stable order, leaving out what git ignores.
pub fn walk(start: &Path, depth: Option<usize>, config: &Config) -> ignore::Walk {
    let private = config.private.clone();
    let start_here = start.to_path_buf();
    ignore::WalkBuilder::new(start)
        .max_depth(depth)
        .hidden(false)
        .follow_links(false)
        .require_git(false)
        .parents(false)
        .git_global(false)
        .filter_entry(move |entry| {
            let path = entry.path();
            // Reading some files of the kernel never ends.
            let kernel = cfg!(unix) && start_here == Path::new("/") && ["/proc", "/sys", "/dev"].iter().any(|p| path == Path::new(p));
            entry.file_name() != ".git" && !kernel && Some(path) != private.as_deref()
        })
        .sort_by_file_name(|a, b| a.cmp(b))
        .build()
}

pub fn size(bytes: u64) -> String {
    match bytes {
        0..=1023 => format!("{bytes} B"),
        1024..=1_048_575 => format!("{:.1} KB", bytes as f64 / 1024.0),
        _ => format!("{:.1} MB", bytes as f64 / 1_048_576.0),
    }
}
