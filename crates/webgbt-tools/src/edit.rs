use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cap_std::fs::{Dir, OpenOptions};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use webgbt_core::config::write_private;
use webgbt_core::tool::{Capability, Context, Need, Output, Plan, RunFuture, Shorten, Tool};
use webgbt_core::{Config, random_hex, sha256_hex};
use webgbt_protocol::{ErrorCode, ToolError, ToolSpec};

use crate::paths::{self, Place, explain};
use crate::read::load;
use crate::{blocking_failed, parse};

const MAX_NEW_BYTES: usize = 1024 * 1024;
const MAX_EDITS: usize = 50;
/// Edits that can still be undone.
const KEPT: usize = 200;

/// Several edits, one card, one undo: a change that belongs together stays together.
pub struct EditFiles;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    edits: Vec<Edit>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Edit {
    path: String,
    old_text: String,
    new_text: String,
}

/// The new content of one file.
#[derive(Clone)]
struct Change {
    place: Place,
    old: String,
    content: String,
    /// Hash of the file the user saw the diff for. `None` for a new file.
    before: Option<String>,
}

impl Tool for EditFiles {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "edit_files".into(),
            version: 1,
            title: "Edit files".into(),
            description: "Make one or more edits as a single change. Each replaces old_text, which must occur exactly once in the file, with new_text. \
                          An empty old_text creates a new file, with its folders. Either all edits are made or none."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "edits": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": { "path": { "type": "string" }, "old_text": { "type": "string" }, "new_text": { "type": "string" } },
                            "required": ["path", "old_text", "new_text"],
                            "additionalProperties": false
                        }
                    }
                },
                "required": ["edits"],
                "additionalProperties": false
            }),
            read_only: false,
            destructive: true,
        }
    }
    fn need(&self) -> Need {
        Need::Write
    }
    fn plan(&self, config: &Arc<Config>, args: Value) -> Result<Plan, ToolError> {
        let args: Args = parse(args)?;
        if args.edits.is_empty() || args.edits.len() > MAX_EDITS {
            return Err(ToolError::new(ErrorCode::InvalidArguments, format!("Give 1 to {MAX_EDITS} edits.")));
        }
        let changes = work_out(config, &args.edits)?;
        let root = changes[0].place.root.name.clone();
        if changes.iter().any(|c| c.place.root.name != root) {
            return Err(ToolError::new(ErrorCode::InvalidArguments, "Edits in different folders need separate calls."));
        }
        let mut preview = String::new();
        let mut runs = Vec::new();
        for change in &changes {
            let kind = if change.before.is_some() { "" } else { " (new file)" };
            let diff = similar::TextDiff::from_lines(&change.old, &change.content).unified_diff().context_radius(3).to_string();
            preview.push_str(&format!("=== {}{kind}\n{diff}\n", change.place.shown()));
            if runs_by_itself(&change.place.real) {
                runs.push(change.place.shown());
            }
        }
        let names: Vec<String> = changes.iter().map(|c| c.place.shown()).collect();
        Ok(Plan {
            capability: Capability::Write { root, runs_code: !runs.is_empty() },
            summary: format!("Edit {}", names.join(", ")),
            preview,
            warnings: if runs.is_empty() { vec![] } else { vec![format!("Other programs may run what is in {}.", runs.join(", "))] },
            data: Box::new((changes, args.edits)),
        })
    }
    fn run<'a>(&'a self, context: Context, plan: &'a Plan) -> RunFuture<'a> {
        Box::pin(async move {
            // Short and not interruptible: a half-done edit is worse than a finished one.
            let (changes, edits) = plan.data.downcast_ref::<(Vec<Change>, Vec<Edit>)>().ok_or_else(blocking_failed)?.clone();
            tokio::task::spawn_blocking(move || {
                // Calls run side by side, but checking and writing files must not interleave.
                static TURN: Mutex<()> = Mutex::new(());
                let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
                // Nobody approved an exact diff, so the edit is made on the file as it is now.
                let changes = if context.config.full_access { work_out(&context.config, &edits)? } else { changes };
                apply(&changes, &context.state, &context.operation_id)
            })
            .await
            .map_err(|_| blocking_failed())?
        })
    }
}

fn work_out(config: &Config, edits: &[Edit]) -> Result<Vec<Change>, ToolError> {
    let mut changes = Vec::new();
    for edit in edits {
        add(config, &mut changes, edit.clone())?;
    }
    Ok(changes)
}

/// Work out one edit on top of the earlier ones.
fn add(config: &Config, changes: &mut Vec<Change>, edit: Edit) -> Result<(), ToolError> {
    let conflict = |text: String| ToolError::new(ErrorCode::Conflict, text);
    if edit.new_text.contains("[redacted:") {
        return Err(conflict(
            "new_text contains a [redacted:…] mark. Writing it would destroy the real value; leave that part out of the edit.".into(),
        ));
    }
    if edit.new_text.len() > MAX_NEW_BYTES {
        return Err(ToolError::new(ErrorCode::TooLarge, "new_text is larger than 1 MB."));
    }
    if edit.old_text.is_empty() {
        let place = paths::new_file(config, &edit.path)?;
        refuse_git(&place)?;
        let place = match place.open_root()?.symlink_metadata(&place.real) {
            // An empty file has no text to name, and nothing to lose.
            Ok(found) if found.is_file() && found.len() == 0 => {
                let (text, hash) = load(&place.open_root()?, &place)?;
                changes.push(Change { place, old: text, content: edit.new_text, before: Some(hash) });
                return Ok(());
            }
            _ => place,
        };
        let planned = changes.iter().any(|c| c.place.root.name == place.root.name && c.place.real == place.real);
        if planned || place.open_root()?.symlink_metadata(&place.real).is_ok() {
            return Err(conflict(format!("{} already exists. Give the old_text to replace.", place.shown())));
        }
        changes.push(Change { place, old: String::new(), content: edit.new_text, before: None });
        return Ok(());
    }
    // An earlier edit of this call may have created the file.
    let known = paths::new_file(config, &edit.path)
        .ok()
        .and_then(|p| changes.iter().position(|c| c.place.real == p.real && c.place.root.name == p.root.name));
    let index = match known {
        Some(index) => index,
        None => {
            let place = paths::existing(config, &edit.path)?;
            refuse_git(&place)?;
            match changes.iter().position(|c| c.place.real == place.real && c.place.root.name == place.root.name) {
                Some(index) => index,
                None => {
                    let (text, hash) = load(&place.open_root()?, &place)?;
                    changes.push(Change { place, old: text.clone(), content: text, before: Some(hash) });
                    changes.len() - 1
                }
            }
        }
    };
    let change = &mut changes[index];
    let name = change.place.shown();
    // Models write \n. Match the line ends the file really has.
    let windows_lines = change.content.contains("\r\n") && !edit.old_text.contains("\r\n");
    let fix = |t: &str| if windows_lines { t.replace("\r\n", "\n").replace('\n', "\r\n") } else { t.to_string() };
    let (old_text, new_text) = (fix(&edit.old_text), fix(&edit.new_text));
    match change.content.matches(&old_text).count() {
        1 => {}
        0 if edit.old_text.contains("[redacted:") => {
            return Err(conflict("old_text contains a [redacted:…] mark. Choose lines without it.".into()));
        }
        0 => return Err(conflict(format!("old_text was not found in {name}. Read the file again."))),
        n => return Err(conflict(format!("old_text occurs {n} times in {name}. Include more lines around it."))),
    }
    if old_text == new_text {
        return Err(conflict(format!("The edit of {name} changes nothing.")));
    }
    change.content = change.content.replacen(&old_text, &new_text, 1);
    Ok(())
}

/// Hooks and settings inside `.git` run programs.
fn refuse_git(place: &Place) -> Result<(), ToolError> {
    if place.real.components().any(|c| c.as_os_str().eq_ignore_ascii_case(".git")) {
        return Err(ToolError::new(ErrorCode::NotPermitted, "Files inside .git are changed with git commands only."));
    }
    Ok(())
}

/// Files that other programs run without being asked deserve their own look.
fn runs_by_itself(path: &Path) -> bool {
    let shown = format!("/{}", path.to_string_lossy().replace('\\', "/").to_lowercase());
    let name = shown.rsplit('/').next().unwrap_or_default();
    ["/.github/", "/.gitlab", "/.vscode/", "/.idea/", "/.husky/", "/.cargo/", "/.devcontainer/"].iter().any(|part| shown.contains(part))
        || matches!(
            name,
            "makefile"
                | "justfile"
                | "package.json"
                | "build.rs"
                | "conftest.py"
                | "setup.py"
                | "pyproject.toml"
                | ".envrc"
                | ".bashrc"
                | ".zshrc"
                | ".profile"
                | ".pre-commit-config.yaml"
                | "gruntfile.js"
                | "gulpfile.js"
                | "dockerfile"
                | ".npmrc"
                | ".gitattributes"
        )
        || [".sh", ".bat", ".cmd", ".ps1", ".gradle", ".gradle.kts"].iter().any(|end| name.ends_with(end))
}

// ---- applying and undoing ----

/// What is needed to take one operation back.
#[derive(Serialize, Deserialize)]
struct Record {
    operation: String,
    root: String,
    files: BTreeMap<String, Saved>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    /// Content before the edit. `None` when the edit created the file.
    before: Option<String>,
    after_sha256: String,
}

fn history(state: &Path) -> PathBuf {
    state.join("history")
}

fn relative(place: &Place) -> String {
    place.real.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

fn apply(changes: &[Change], state: &Path, operation: &str) -> Result<Output, ToolError> {
    let dir = changes[0].place.open_root()?;
    let changed = |place: &Place| {
        ToolError::new(
            ErrorCode::Conflict,
            format!("{} changed after the request was made. Nothing was written. Read it again.", place.shown()),
        )
    };
    for change in changes {
        let place = &change.place;
        let same = match &change.before {
            Some(before) => load(&dir, place)?.1 == *before,
            None => dir.symlink_metadata(&place.real).is_err(),
        };
        if !same {
            return Err(changed(place));
        }
    }
    // The way back is saved before the first file changes.
    let record = Record {
        operation: operation.into(),
        root: changes[0].place.root.name.clone(),
        files: changes
            .iter()
            .map(|c| {
                let before = c.before.is_some().then(|| c.old.clone());
                (relative(&c.place), Saved { before, after_sha256: sha256_hex(c.content.as_bytes()) })
            })
            .collect(),
    };
    let folder = history(state);
    let bytes = serde_json::to_vec(&record).unwrap_or_default();
    write_private(&folder.join(format!("{operation}.json")), &bytes)
        .map_err(|e| ToolError::new(ErrorCode::Failed, format!("The copy for undo could not be saved, so nothing was changed: {e}")))?;
    forget_old(&folder);

    for (index, change) in changes.iter().enumerate() {
        let parent = change.place.real.parent().filter(|p| !p.as_os_str().is_empty());
        let result = match change.before {
            Some(_) => replace(&dir, &change.place.real, change.content.as_bytes()),
            None => {
                parent.map_or(Ok(()), |p| dir.create_dir_all(p)).and_then(|()| create(&dir, &change.place.real, change.content.as_bytes()))
            }
        };
        if let Err(error) = result {
            for done in changes[..index].iter().rev() {
                let _ = match done.before {
                    Some(_) => replace(&dir, &done.place.real, done.old.as_bytes()),
                    None => dir.remove_file(&done.place.real),
                };
            }
            let problem = explain(&error, &change.place.root, &change.place.real);
            return Err(ToolError::new(problem.code, format!("{} All edits of this call were taken back.", problem.message)));
        }
    }
    let text = changes.iter().map(|c| format!("Saved {} ({} lines)\n", c.place.shown(), c.content.lines().count())).collect();
    Ok(Output { ok: true, text, shorten: Shorten::Fits, truncated: false, redactions: 0 })
}

fn create(dir: &Dir, target: &Path, content: &[u8]) -> std::io::Result<()> {
    let mut file = dir.open_with(target, OpenOptions::new().write(true).create_new(true))?;
    file.write_all(content).and_then(|()| file.sync_all())
}

/// Swap in the new content in one step, keeping the file's permissions.
fn replace(dir: &Dir, target: &Path, content: &[u8]) -> std::io::Result<()> {
    let permissions = dir.metadata(target)?.permissions();
    let temporary = target.with_file_name(format!(".webgbt-{}.tmp", random_hex(8)));
    let result = create(dir, &temporary, content)
        .and_then(|()| dir.set_permissions(&temporary, permissions))
        .and_then(|()| dir.rename(&temporary, dir, target));
    if result.is_err() {
        let _ = dir.remove_file(&temporary);
    }
    result
}

fn forget_old(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    let mut files: Vec<_> = entries.flatten().filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path()))).collect();
    files.sort();
    let extra = files.len().saturating_sub(KEPT);
    for (_, path) in &files[..extra] {
        let _ = std::fs::remove_file(path);
    }
}

/// Operations whose edits can be taken back.
pub fn undoable(state: &Path) -> Vec<String> {
    let entries = std::fs::read_dir(history(state)).into_iter().flatten().flatten();
    entries.filter_map(|e| e.file_name().to_str()?.strip_suffix(".json").map(String::from)).collect()
}

/// Put files back as they were before an operation. Only a person may ask for
/// this, from the console. Refuses if anything changed since.
pub fn undo(config: &Config, state: &Path, operation: &str) -> Result<String, String> {
    if !operation.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err("This is not an operation.".into());
    }
    let path = history(state).join(format!("{operation}.json"));
    let bytes = std::fs::read(&path).map_err(|_| "This edit can no longer be undone.")?;
    let record: Record = serde_json::from_slice(&bytes).map_err(|_| "The saved copy is damaged.")?;
    let mut steps = Vec::new();
    for (name, saved) in &record.files {
        let place = paths::existing(config, &format!("{}/{name}", record.root)).map_err(|e| e.message)?;
        let dir = place.open_root().map_err(|e| e.message)?;
        let (_, now) = load(&dir, &place).map_err(|e| e.message)?;
        if now != saved.after_sha256 {
            return Err(format!("{} was changed again after this edit, so nothing was undone.", place.shown()));
        }
        steps.push((dir, place, saved));
    }
    for (dir, place, saved) in &steps {
        match &saved.before {
            Some(before) => replace(dir, &place.real, before.as_bytes()),
            None => dir.remove_file(&place.real),
        }
        .map_err(|e| format!("{}: {e}", place.shown()))?;
    }
    let _ = std::fs::remove_file(&path);
    Ok(format!("{} files are as they were before.", steps.len()))
}
