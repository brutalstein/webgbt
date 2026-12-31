//! The extension point: everything WebGBT can do is a [`Tool`].

use std::any::Any;
use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use serde_json::Value;
use tokio_util::sync::CancellationToken;
use webgbt_protocol::{Status, ToolError, ToolSpec};

use crate::Config;

/// What a tool needs before it is offered to a client at all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Need {
    Read,
    Write,
    Command,
    Extensions,
}

/// The exact permission one call needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Capability {
    /// Names of the opened folders. Reveals nothing inside them.
    ListRoots,
    /// Start other calls, each of which needs its own permission.
    Batch,
    Read {
        root: String,
    },
    /// `runs_code` marks files that other programs run by themselves.
    Write {
        root: String,
        runs_code: bool,
    },
    Command {
        root: String,
        cwd: String,
        argv: Vec<String>,
    },
    /// Only ever granted by a person, never asked for by a tool.
    AnyCommand {
        root: String,
    },
    /// Names of installed extensions, their tools and their files.
    SeeExtensions,
    /// Fetch an extension. Runs nothing.
    Download {
        source: String,
    },
    /// Run an extension's set-up and start its servers.
    EnableExtension {
        name: String,
    },
    /// `definition` is a hash, so that a changed tool needs a new answer.
    ExtensionTool {
        tool: String,
        definition: String,
    },
}

impl Capability {
    pub fn root(&self) -> Option<&str> {
        match self {
            Capability::ListRoots
            | Capability::Batch
            | Capability::SeeExtensions
            | Capability::Download { .. }
            | Capability::EnableExtension { .. }
            | Capability::ExtensionTool { .. } => None,
            Capability::Read { root }
            | Capability::Write { root, .. }
            | Capability::Command { root, .. }
            | Capability::AnyCommand { root } => Some(root),
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            Capability::ListRoots => "list_roots",
            Capability::Batch => "batch",
            Capability::Read { .. } => "read",
            Capability::Write { .. } => "write",
            Capability::Command { .. } => "command",
            Capability::AnyCommand { .. } => "any_command",
            Capability::SeeExtensions => "see_extensions",
            Capability::Download { .. } => "download",
            Capability::EnableExtension { .. } => "enable_extension",
            Capability::ExtensionTool { .. } => "extension_tool",
        }
    }
}

/// A checked call, ready to be shown to a person and then run unchanged.
pub struct Plan {
    pub capability: Capability,
    /// One line saying what will happen.
    pub summary: String,
    /// Full detail for the approval card, such as a diff or an argument list.
    pub preview: String,
    /// Things a person should notice before approving.
    pub warnings: Vec<String>,
    /// Tool-private data carried from planning to running.
    pub data: Box<dyn Any + Send + Sync>,
}

/// How to shorten text that is over the budget.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shorten {
    /// The tool already kept to the budget.
    Fits,
    /// Keep the beginning and the end; the rest can be fetched by line.
    HeadTail,
}

pub struct Output {
    pub ok: bool,
    pub text: String,
    pub shorten: Shorten,
    pub truncated: bool,
    pub redactions: u32,
}

/// Which queue a call waits in. A long call must not keep short ones waiting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lane {
    Call,
    Command,
    Agent,
    /// Only starts others, so it takes nobody's place.
    Batch,
    /// Keeps running until it is stopped, and nobody waits for its end.
    Background,
}

/// Where a running tool shows its output so far.
#[derive(Clone, Default)]
pub struct Live(Arc<Mutex<Option<LiveText>>>);
type LiveText = Arc<dyn Fn() -> String + Send + Sync>;

impl Live {
    pub fn show(&self, text: impl Fn() -> String + Send + Sync + 'static) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(text));
    }
    pub fn text(&self) -> Option<String> {
        let text = self.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
        text.map(|text| text())
    }
    pub(crate) fn clear(&self) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).take();
    }
}

/// Looks up how an operation ended.
pub type Outcome = Arc<dyn Fn(&str) -> Option<Status> + Send + Sync>;

#[derive(Clone)]
pub struct Context {
    pub config: Arc<Config>,
    pub cancel: CancellationToken,
    /// Private folder for a tool's own records.
    pub state: PathBuf,
    pub operation_id: String,
    /// Outcome of an earlier operation of the same connection.
    pub outcome: Outcome,
    pub live: Live,
}

pub type RunFuture<'a> = Pin<Box<dyn Future<Output = Result<Output, ToolError>> + Send + 'a>>;

pub trait Tool: Send + Sync + 'static {
    fn spec(&self) -> ToolSpec;

    fn need(&self) -> Need;

    /// Check the arguments and describe the effect. Must not change anything.
    /// May block; the engine calls it off the async threads.
    fn plan(&self, config: &Arc<Config>, args: Value) -> Result<Plan, ToolError>;

    fn lane(&self, plan: &Plan) -> Lane {
        if matches!(plan.capability, Capability::Command { .. }) { Lane::Command } else { Lane::Call }
    }

    /// Carry out a plan this tool made. Must stop soon after `context.cancel`.
    fn run<'a>(&'a self, context: Context, plan: &'a Plan) -> RunFuture<'a>;

    /// End whatever the tool keeps running between calls.
    fn stop(&self) {}
}
