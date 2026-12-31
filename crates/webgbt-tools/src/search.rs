use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ignore::overrides::OverrideBuilder;
use regex::RegexBuilder;
use serde::Deserialize;
use serde_json::{Value, json};
use webgbt_core::tool::{Capability, Context, Need, Output, Plan, RunFuture, Shorten, Tool};
use webgbt_core::{Config, display, redact};
use webgbt_protocol::{ErrorCode, ToolError, ToolSpec};

use crate::paths::{self, Place, is_sensitive, shown};
use crate::read::{load, walk};
use crate::{blocking_failed, parse};

const DEFAULT_RESULTS: usize = 50;
const MAX_RESULTS: usize = 500;
const MAX_LINE: usize = 240;
const TIME_LIMIT: Duration = Duration::from_secs(20);

pub struct Search;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    query: String,
    path: String,
    #[serde(default)]
    regex: bool,
    glob: Option<String>,
    max_results: Option<usize>,
}

struct SearchPlan {
    place: Place,
    pattern: regex::Regex,
    glob: Option<ignore::overrides::Override>,
    max: usize,
}

impl Tool for Search {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "search".into(),
            version: 1,
            title: "Search in files".into(),
            description: "Find text in files under a folder. Lower-case queries ignore case.".into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string" },
                    "path": { "type": "string", "description": "Folder or file to search, like demo/src" },
                    "regex": { "type": "boolean", "description": "Read query as a regular expression" },
                    "glob": { "type": "string", "description": "Only files like *.rs" },
                    "max_results": { "type": "integer", "minimum": 1, "maximum": MAX_RESULTS, "description": "Default 50" }
                },
                "required": ["query", "path"],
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
        let invalid = |text: String| ToolError::new(ErrorCode::InvalidArguments, text);
        if args.query.is_empty() {
            return Err(invalid("The query is empty.".into()));
        }
        let place = paths::existing(config, &args.path)?;
        let source = if args.regex { args.query.clone() } else { regex::escape(&args.query) };
        let pattern = RegexBuilder::new(&source)
            .case_insensitive(!args.query.chars().any(char::is_uppercase))
            .size_limit(1 << 20)
            .build()
            .map_err(|e| invalid(format!("The regular expression is not valid: {e}")))?;
        let glob = match &args.glob {
            None => None,
            Some(glob) if glob.starts_with('!') => return Err(invalid("The glob must say what to include.".into())),
            Some(glob) => Some(
                OverrideBuilder::new(place.absolute())
                    .add(glob)
                    .and_then(|b| b.build())
                    .map_err(|e| invalid(format!("The glob is not valid: {e}")))?,
            ),
        };
        Ok(Plan {
            capability: Capability::Read { root: place.root.name.clone() },
            summary: format!("Search for \"{}\" in {}", display::shorten(&args.query, 80), place.shown()),
            preview: String::new(),
            warnings: vec![],
            data: Box::new(SearchPlan { place, pattern, glob, max: args.max_results.unwrap_or(DEFAULT_RESULTS).clamp(1, MAX_RESULTS) }),
        })
    }
    fn run<'a>(&'a self, context: Context, plan: &'a Plan) -> RunFuture<'a> {
        let Some(plan) = plan.data.downcast_ref::<SearchPlan>() else {
            return Box::pin(async { Err(blocking_failed()) });
        };
        let plan = SearchPlan { place: plan.place.clone(), pattern: plan.pattern.clone(), glob: plan.glob.clone(), max: plan.max };
        Box::pin(async move { tokio::task::spawn_blocking(move || search(&plan, &context)).await.map_err(|_| blocking_failed())? })
    }
}

fn search(plan: &SearchPlan, context: &Context) -> Result<Output, ToolError> {
    let dir = plan.place.open_root()?;
    let started = Instant::now();
    let (mut out, mut found, mut files, mut redactions) = (String::new(), 0, 0, 0);
    let mut stopped = None;
    'files: for entry in walk(&plan.place.absolute(), None, &context.config) {
        if context.cancel.is_cancelled() {
            break;
        }
        if started.elapsed() > TIME_LIMIT {
            stopped = Some("the time limit was reached");
            break;
        }
        let Ok(entry) = entry else { continue };
        if !entry.file_type().is_some_and(|kind| kind.is_file()) {
            continue;
        }
        if plan.glob.as_ref().is_some_and(|glob| !glob.matched(entry.path(), false).is_whitelist()) {
            continue;
        }
        let Ok(relative) = entry.path().strip_prefix(&plan.place.root.path).map(PathBuf::from) else { continue };
        if is_sensitive(&relative) {
            continue;
        }
        let place = Place { root: plan.place.root.clone(), real: relative };
        // Opened through the folder handle, so a file swapped for a link still cannot lead outside.
        let Ok((text, _)) = load(&dir, &place) else { continue };
        // Match the cleaned text: a query must not be able to guess a secret letter by letter.
        let (clean, _) = redact::redact(&text);
        let mut first = true;
        for (number, line) in clean.lines().enumerate() {
            if !plan.pattern.is_match(line) {
                continue;
            }
            if found == plan.max || out.len() > context.config.limits.reply_bytes {
                stopped = Some("there are more matches; narrow the search");
                break 'files;
            }
            if first {
                files += 1;
                out.push_str(&format!("{}\n", shown(&place.root.name, &place.real)));
                first = false;
            }
            found += 1;
            redactions += line.matches("[redacted:").count() as u32;
            out.push_str(&format!("  {}: {}\n", number + 1, display::shorten(line.trim_end(), MAX_LINE)));
        }
    }
    if found == 0 {
        out.push_str("No matches.\n");
    } else {
        out.push_str(&format!("[{found} matching lines in {files} files]\n"));
    }
    if let Some(reason) = stopped {
        out.push_str(&format!("[stopped: {reason}]\n"));
    }
    Ok(Output { ok: true, text: out, shorten: Shorten::Fits, truncated: stopped.is_some(), redactions })
}
