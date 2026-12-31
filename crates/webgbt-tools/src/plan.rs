//! A plan that outlives a chat. Models forget the start of a long conversation
//! and stop early; the plan holds the user's own words and says what is open.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use webgbt_core::config::{valid_name, write_private};
use webgbt_core::tool::{Capability, Context, Need, Output, RunFuture, Shorten, Tool};
use webgbt_core::{Config, display, now_ms, redact, sha256_hex};
use webgbt_protocol::{ErrorCode, Status, ToolError, ToolSpec};

use crate::paths::{self, Place, shown};
use crate::{blocking_failed, parse};

const MAX_ITEMS: usize = 100;
const MAX_TEXT: usize = 500;
const MAX_REQUEST: usize = 32 * 1024;
const MAX_NOTES: usize = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Todo,
    Doing,
    Done,
    Dropped,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub id: u32,
    pub text: String,
    pub state: State,
    /// What shows that it is done, or why it was dropped.
    #[serde(default)]
    pub evidence: String,
    /// The evidence names an operation that WebGBT itself saw succeed.
    #[serde(default)]
    pub checked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Note {
    pub time_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SavedPlan {
    /// The folder it belongs to, as it is shown.
    #[serde(default)]
    pub folder: String,
    pub goal: String,
    /// The user's request, word for word.
    pub request: String,
    pub items: Vec<Item>,
    pub notes: Vec<Note>,
    pub created_ms: u64,
    pub updated_ms: u64,
}

impl SavedPlan {
    pub fn open(&self) -> usize {
        self.items.iter().filter(|i| matches!(i.state, State::Todo | State::Doing)).count()
    }

    pub fn render(&self, full: bool) -> String {
        let mut out = format!("Goal: {}\n", self.goal);
        for item in &self.items {
            let mark = match item.state {
                State::Todo => "[ ]",
                State::Doing => "[~]",
                State::Done => "[x]",
                State::Dropped => "[-]",
            };
            let evidence = match (item.evidence.as_str(), item.checked) {
                ("", _) => String::new(),
                (text, true) => format!(" — {text} (seen by WebGBT)"),
                (text, false) => format!(" — {text}"),
            };
            out.push_str(&format!("{mark} {}. {}{evidence}\n", item.id, item.text));
        }
        let shown = if full { 10 } else { 0 };
        for note in self.notes.iter().rev().take(shown).rev() {
            out.push_str(&format!("Note: {}\n", note.text));
        }
        if full {
            out.push_str(&format!("The user asked, word for word:\n{}\n", self.request.trim()));
        }
        out.push_str(&match self.open() {
            0 => "Nothing is open. Compare the result with the user's words once more before you say it is finished.\n".to_string(),
            n => format!("{n} of {} still open. Go on with the next one; do not call the work finished yet.\n", self.items.len()),
        });
        out
    }
}

/// Name of the file for a folder's plan. An opened folder is known by its name;
/// with full access any folder can have a plan, known by its path.
pub fn folder_of(place: &Place) -> Option<String> {
    let whole = place.real.as_os_str().is_empty();
    if valid_name(&place.root.name).is_ok() {
        return whole.then(|| place.root.name.to_lowercase());
    }
    let last = place.real.file_name().filter(|_| place.absolute().is_dir())?.to_string_lossy();
    let last: String = last.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-').take(30).collect();
    let path = if cfg!(windows) { place.shown().to_lowercase() } else { place.shown() };
    Some(format!("{}-{}", last.to_lowercase(), &sha256_hex(path.as_bytes())[..12]))
}

fn file(state: &Path, folder: &str) -> PathBuf {
    state.join("plans").join(format!("{folder}.json"))
}

fn read(path: &Path) -> Option<SavedPlan> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

pub fn load(state: &Path, place: &Place) -> Option<SavedPlan> {
    read(&file(state, &folder_of(place)?))
}

/// The plans worked on last, newest first.
pub fn recent(state: &Path, most: usize) -> Vec<SavedPlan> {
    let files = std::fs::read_dir(state.join("plans")).into_iter().flatten().flatten().map(|entry| entry.path());
    let mut plans: Vec<SavedPlan> = files.filter_map(|path| read(&path)).filter(|plan| !plan.folder.is_empty()).collect();
    plans.sort_by_key(|plan| std::cmp::Reverse(plan.updated_ms));
    plans.truncate(most);
    plans
}

pub struct UpdatePlan;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    folder: String,
    goal: Option<String>,
    request: Option<String>,
    #[serde(default)]
    add: Vec<String>,
    #[serde(default)]
    set: Vec<Change>,
    note: Option<String>,
    #[serde(default)]
    replace: bool,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Change {
    id: u32,
    state: State,
    #[serde(default)]
    evidence: String,
}

impl Tool for UpdatePlan {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "update_plan".into(),
            version: 1,
            title: "Update the plan".into(),
            description: "Keep the plan for a folder on the user's computer, so that work survives a long or new chat. \
                          Begin with goal, the user's request word for word, and one item for each thing they asked for. \
                          Mark items as you go. Done needs evidence: what you checked, or the operation_id of a passing command."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "folder": { "type": "string" },
                    "goal": { "type": "string", "description": "Starts a new plan" },
                    "request": { "type": "string", "description": "The user's request, word for word. Needed with goal" },
                    "add": { "type": "array", "items": { "type": "string" }, "description": "New items" },
                    "set": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "id": { "type": "integer" },
                                "state": { "enum": ["todo", "doing", "done", "dropped"] },
                                "evidence": { "type": "string", "description": "For done: proof. For dropped: the reason" }
                            },
                            "required": ["id", "state"],
                            "additionalProperties": false
                        }
                    },
                    "note": { "type": "string", "description": "A decision or finding a later chat needs" },
                    "replace": { "type": "boolean", "description": "Put aside a plan that still has open items. Ask the user first" }
                },
                "required": ["folder"],
                "additionalProperties": false
            }),
            // It writes, though only WebGBT's own records.
            read_only: false,
            destructive: false,
        }
    }
    fn need(&self) -> Need {
        Need::Read
    }

    fn plan(&self, config: &Arc<Config>, args: Value) -> Result<webgbt_core::tool::Plan, ToolError> {
        let args: Args = parse(args)?;
        let invalid = |text: String| ToolError::new(ErrorCode::InvalidArguments, text);
        let place = paths::existing(config, &args.folder)?;
        let Some(folder) = folder_of(&place) else {
            return Err(invalid(format!("A plan belongs to a whole folder: use \"{}\".", shown(&place.root.name, Path::new("")))));
        };
        let texts = args.add.iter().chain(&args.goal).chain(&args.note).chain(args.set.iter().map(|c| &c.evidence));
        if texts.clone().any(|t| t.chars().count() > MAX_TEXT) {
            return Err(invalid(format!("Keep each goal, item, note and evidence under {MAX_TEXT} characters.")));
        }
        if args.add.iter().any(|t| t.trim().is_empty()) {
            return Err(invalid("An item is empty.".into()));
        }
        if args.request.as_ref().is_some_and(|r| r.len() > MAX_REQUEST) {
            return Err(invalid("The request is longer than 32 KB.".into()));
        }
        if args.goal.is_some() && (args.request.as_ref().is_none_or(|r| r.trim().is_empty()) || args.add.is_empty()) {
            return Err(invalid("A new plan needs the user's request, word for word, and its items in add.".into()));
        }
        for change in &args.set {
            if matches!(change.state, State::Done | State::Dropped) && change.evidence.trim().is_empty() {
                let what = if change.state == State::Done { "what shows that it is done" } else { "why it is dropped" };
                return Err(invalid(format!("Item {}: say in evidence {what}.", change.id)));
            }
        }
        Ok(webgbt_core::tool::Plan {
            capability: Capability::Read { root: place.root.name.clone() },
            summary: format!("Update the plan of {}", place.shown()),
            preview: args.goal.iter().chain(&args.add).map(|t| format!("{}\n", t.trim())).collect(),
            warnings: vec![],
            data: Box::new((folder, place.shown(), args)),
        })
    }

    fn run<'a>(&'a self, context: Context, plan: &'a webgbt_core::tool::Plan) -> RunFuture<'a> {
        Box::pin(async move {
            let (file, folder, args) = plan.data.downcast_ref::<(String, String, Args)>().ok_or_else(blocking_failed)?.clone();
            tokio::task::spawn_blocking(move || apply(&context, &file, &folder, args)).await.map_err(|_| blocking_failed())?
        })
    }
}

fn tidy(text: &str) -> String {
    display::visible(redact::redact(text.trim()).0.as_ref()).replace('\n', " ")
}

fn apply(context: &Context, name: &str, folder: &str, args: Args) -> Result<Output, ToolError> {
    // Two chats may update one plan; read, change and write must not interleave.
    static TURN: Mutex<()> = Mutex::new(());
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    let conflict = |text: String| ToolError::new(ErrorCode::Conflict, text);
    let failed = |e: std::io::Error| ToolError::new(ErrorCode::Failed, format!("The plan could not be saved: {e}"));
    let path = file(&context.state, name);
    let existing = read(&path);

    let mut plan = match (args.goal, existing) {
        (None, None) => return Err(conflict(format!("{folder} has no plan yet. Begin one with goal, request and add."))),
        (None, Some(plan)) => plan,
        (Some(_), Some(old)) if old.open() > 0 && !args.replace => {
            return Err(conflict(format!(
                "There is a plan with open items. Continue it, or ask the user before you replace it.\n{}",
                old.render(false)
            )));
        }
        (Some(goal), old) => {
            if let Some(old) = old {
                let aside = path.with_file_name("old").join(format!("{name}-{}.json", old.created_ms));
                write_private(&aside, &serde_json::to_vec_pretty(&old).unwrap_or_default()).map_err(failed)?;
            }
            let request = redact::redact(args.request.as_deref().unwrap_or_default()).0.into_owned();
            SavedPlan {
                folder: String::new(),
                goal: tidy(&goal),
                request,
                items: vec![],
                notes: vec![],
                created_ms: now_ms(),
                updated_ms: 0,
            }
        }
    };
    if plan.items.len() + args.add.len() > MAX_ITEMS {
        return Err(conflict(format!("A plan holds at most {MAX_ITEMS} items.")));
    }
    for text in args.add {
        let id = plan.items.iter().map(|i| i.id).max().unwrap_or(0) + 1;
        plan.items.push(Item { id, text: tidy(&text), state: State::Todo, evidence: String::new(), checked: false });
    }
    for change in args.set {
        let mut checked = false;
        if change.state == State::Done
            && let Some(id) = change.evidence.split(|c: char| !c.is_ascii_alphanumeric() && c != '_').find(|w| w.starts_with("op_"))
        {
            match (context.outcome)(id) {
                Some(Status::Ok) => checked = true,
                Some(_) => return Err(conflict(format!("Item {}: the operation {id} did not succeed, so it is no proof.", change.id))),
                None => return Err(conflict(format!("Item {}: there is no operation {id} in this session.", change.id))),
            }
        }
        let item =
            plan.items.iter_mut().find(|i| i.id == change.id).ok_or_else(|| conflict(format!("The plan has no item {}.", change.id)))?;
        item.state = change.state;
        item.evidence = tidy(&change.evidence);
        item.checked = checked;
    }
    if let Some(note) = args.note {
        plan.notes.push(Note { time_ms: now_ms(), text: tidy(&note) });
        let extra = plan.notes.len().saturating_sub(MAX_NOTES);
        plan.notes.drain(..extra);
    }
    plan.updated_ms = now_ms();
    plan.folder = folder.into();
    write_private(&path, &serde_json::to_vec_pretty(&plan).unwrap_or_default()).map_err(failed)?;
    Ok(Output { ok: true, text: plan.render(false), shorten: Shorten::Fits, truncated: false, redactions: 0 })
}
