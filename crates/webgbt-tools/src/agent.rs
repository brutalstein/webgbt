//! Hand a self-contained task to an agent program on this computer. The user
//! installs it and signs in to it; WebGBT only starts it the documented way.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use serde_json::{Value, json};
use webgbt_core::config::Root;
use webgbt_core::tool::{Capability, Context, Lane, Live, Need, Output, Plan, RunFuture, Shorten, Tool};
use webgbt_core::{Config, display};
use webgbt_protocol::{ErrorCode, ToolError, ToolSpec};

use crate::command::{CommandPlan, execute};
use crate::{blocking_failed, parse, paths};

const MAX_TASK: usize = 64 * 1024;
/// Folder inside a repository for the agents' own copies.
const COPIES: &str = ".worktrees";
const ENDING: &str = "\n\nWork only in the current folder. Nobody can answer questions, so decide yourself and say what you decided. \
    End with a short report: what you changed, how you checked it, and what is still open.";

pub struct StartAgent;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    folder: String,
    task: String,
    #[serde(default)]
    separate_copy: bool,
}

struct Job {
    root: Root,
    folder: PathBuf,
    shown: String,
    command: CommandPlan,
    separate: bool,
}

impl Tool for StartAgent {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "start_agent".into(),
            version: 1,
            title: "Start a helper agent".into(),
            description: "Give one self-contained task to OpenAI's Codex on the user's computer and get its report. It sees only the task text \
                          and the folder. Start several with run_many. With separate_copy each works on its own git branch, for you to review and merge."
                .into(),
            input_schema: json!({
                "type": "object",
                "properties": {
                    "folder": { "type": "string" },
                    "task": { "type": "string", "description": "Everything it needs to know, and how to tell that it is done" },
                    "separate_copy": { "type": "boolean", "description": "Use it when others change the same project" }
                },
                "required": ["folder", "task"],
                "additionalProperties": false
            }),
            read_only: false,
            destructive: true,
        }
    }
    fn need(&self) -> Need {
        Need::Command
    }
    fn lane(&self, _: &Plan) -> Lane {
        Lane::Agent
    }

    fn plan(&self, config: &Arc<Config>, args: Value) -> Result<Plan, ToolError> {
        let args: Args = parse(args)?;
        let invalid = |text: &str| ToolError::new(ErrorCode::InvalidArguments, text);
        if args.task.trim().is_empty() || args.task.len() > MAX_TASK || args.task.contains('\0') {
            return Err(invalid("Describe the task in 1 to 64 KB of text."));
        }
        let place = paths::existing(config, &args.folder)?;
        let folder = place.absolute();
        if !folder.is_dir() {
            return Err(invalid("folder is not a folder."));
        }
        if args.separate_copy && !folder.join(".git").exists() {
            return Err(invalid("separate_copy needs the top folder of a git repository."));
        }
        // With full access the chat may run anything itself, so a sandbox would only get in the way.
        let sandbox = if config.full_access { "danger-full-access" } else { "workspace-write" };
        let words = ["exec", "--skip-git-repo-check", "--sandbox", sandbox];
        let time = Duration::from_secs(config.limits.max_command_seconds);
        let command = CommandPlan::new("codex", words.map(String::from).into(), &folder, &place.root, time, &config.limits.env_pass);
        let mut command = command.map_err(|error| match error.code {
            ErrorCode::NotFound => ToolError::new(
                ErrorCode::NotFound,
                "Codex is not installed on this computer. The user can install it with `npm install -g @openai/codex` and then sign in once \
                 with `codex login`. Until then do the work yourself.",
            ),
            _ => error,
        })?;
        command.input = Some(format!("{}{ENDING}", args.task.trim()));
        let mut argv = vec![command.line()];
        argv.extend([args.separate_copy.to_string(), args.task.clone()]);
        let copy = if args.separate_copy { "\nWorks in its own copy of the project, on a new branch" } else { "" };
        Ok(Plan {
            capability: Capability::Command { root: place.root.name.clone(), cwd: place.shown(), argv },
            summary: format!("Agent in {}: {}", place.shown(), display::shorten(args.task.trim(), 120)),
            preview: format!("Command   {}\nFolder    {}{copy}\n\nTask\n{}", command.line(), folder.display(), args.task.trim()),
            warnings: vec!["The agent runs commands by itself and uses the allowance of the ChatGPT account it is signed in to.".into()],
            data: Box::new(Job { root: place.root.clone(), folder, shown: place.shown(), command, separate: args.separate_copy }),
        })
    }

    fn run<'a>(&'a self, context: Context, plan: &'a Plan) -> RunFuture<'a> {
        Box::pin(async move {
            let job = plan.data.downcast_ref::<Job>().ok_or_else(blocking_failed)?;
            let mut command = job.command.clone();
            let copy = if job.separate { Some(separate(job, &context).await?) } else { None };
            if let Some(copy) = &copy {
                command.cwd = job.folder.join(COPIES).join(copy);
            }
            let report = context.state.join("reports").join(format!("{}.md", context.operation_id));
            if let Some(parent) = report.parent() {
                webgbt_core::config::create_private_dir(parent)
                    .map_err(|e| ToolError::new(ErrorCode::Failed, format!("The report cannot be saved: {e}")))?;
            }
            command.args.extend(["--output-last-message".into(), report.to_string_lossy().into_owned(), "-".into()]);
            let output = execute(&command, context.clone()).await?;
            let said = std::fs::read_to_string(&report).ok().filter(|text| output.ok && !text.trim().is_empty());
            let _ = std::fs::remove_file(&report);
            // The report says it all. Without one, how it ended is in the output.
            let first = output.text.lines().next().unwrap_or_default().to_string();
            let mut text = said.map_or(output.text, |said| format!("{first}\n{}\n", said.trim()));
            if let Some(copy) = &copy {
                let place = format!("{}/{COPIES}/{copy}", job.shown.trim_end_matches('/'));
                let changed = git(job, &["-C", &command.cwd.to_string_lossy(), "status", "--short"], &context).await?;
                text.push_str(&format!(
                    "\nIts copy: {place}, branch webgbt/{copy}. Changed there, not committed:\n{}\
                     Review it, commit it there, merge the branch, then remove the copy with git worktree remove.\n",
                    changed.text.split_once('\n').map_or("", |(_, list)| list)
                ));
            }
            Ok(Output { ok: output.ok, text, shorten: Shorten::HeadTail, truncated: false, redactions: 0 })
        })
    }
}

/// A second working copy of the repository on a branch of its own.
async fn separate(job: &Job, context: &Context) -> Result<String, ToolError> {
    let name: String = context.operation_id.chars().rev().take(8).collect();
    let copies = job.folder.join(COPIES);
    let failed = |e: std::io::Error| ToolError::new(ErrorCode::Failed, format!("The copy could not be made: {e}"));
    std::fs::create_dir_all(&copies).map_err(failed)?;
    // Hides the whole folder from git and from searches of the project.
    std::fs::write(copies.join(".gitignore"), "*\n").map_err(failed)?;
    let path = Path::new(COPIES).join(&name);
    let made = git(job, &["worktree", "add", "-b", &format!("webgbt/{name}"), &path.to_string_lossy()], context).await?;
    if made.ok { Ok(name) } else { Err(ToolError::new(ErrorCode::Failed, format!("The copy could not be made. {}", made.text))) }
}

async fn git(job: &Job, args: &[&str], context: &Context) -> Result<Output, ToolError> {
    let args = args.iter().map(|a| a.to_string()).collect();
    let command = CommandPlan::new("git", args, &job.folder, &job.root, Duration::from_secs(300), &context.config.limits.env_pass)?;
    execute(&command, Context { live: Live::default(), ..context.clone() }).await
}
