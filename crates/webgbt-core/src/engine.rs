//! Life of a call: plan, policy, approval, run, clean, shorten, record.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};
use std::time::{Duration, SystemTime};

use serde_json::{Value, json};
use tokio::sync::{Semaphore, watch};
use tokio_util::sync::CancellationToken;
use webgbt_protocol::{ErrorCode, Reply, Status, ToolCall, ToolError, ToolSpec, VERSION};

use crate::audit::Audit;
use crate::policy::{Decision, Grant, Verdict, can_grant, evaluate};
use crate::registry::{Registry, usable};
use crate::tool::{Capability, Context, Output, Plan, Shorten, Tool};
use crate::{Config, budget, display, random_hex, redact, sha256_hex};

pub const WAIT_TOOL: &str = "wait_operation";
/// Finished operations kept for `wait_operation` and the console.
const KEPT: usize = 200;
/// Calls one connection may have waiting for a person.
const MAX_WAITING: usize = 16;

#[derive(Clone)]
pub struct Engine {
    inner: Arc<Inner>,
}

struct Inner {
    registry: Registry,
    config: RwLock<Loaded>,
    config_path: Option<PathBuf>,
    state: PathBuf,
    operations: Mutex<Vec<Arc<Operation>>>,
    grants: Mutex<Vec<Grant>>,
    audit: Audit,
    paused: AtomicBool,
    calls: Semaphore,
    commands: Semaphore,
    /// Raised on every visible change, so the console knows when to refresh.
    revision: watch::Sender<u64>,
    counter: AtomicU64,
}

struct Loaded {
    config: Arc<Config>,
    modified: Option<SystemTime>,
}

/// One call from request to outcome.
struct Operation {
    id: String,
    number: u64,
    connection: String,
    tool: String,
    key: String,
    created_ms: u64,
    plan: Plan,
    /// From a lane where every request is approved, whatever grants exist.
    always_ask: bool,
    phase: watch::Sender<Phase>,
    decision: Mutex<Option<tokio::sync::oneshot::Sender<Decision>>>,
    cancel: CancellationToken,
    /// Clients holding a connection open for this operation.
    waiters: Mutex<usize>,
    /// The client knows the id, so the operation no longer depends on a connection.
    detached: AtomicBool,
    delivered: AtomicBool,
}

#[derive(Clone)]
struct Phase {
    status: Status,
    code: Option<ErrorCode>,
    /// Complete cleaned text, for later pages.
    text: Arc<str>,
    shorten: Shorten,
    truncated: bool,
    redactions: u32,
}

#[derive(Debug, Clone, Default)]
pub struct SubmitOptions {
    /// Name the client gave this request. Requests with different names are never the same request.
    pub request_name: Option<String>,
    /// Ask a person even when a grant exists.
    pub always_ask: bool,
    /// Return the operation id at once instead of waiting.
    pub no_wait: bool,
    /// Run again even if an identical finished result is waiting.
    pub rerun: bool,
}

/// What the console shows about an operation.
#[derive(Debug, Clone, serde::Serialize)]
pub struct OperationView {
    pub id: String,
    pub number: u64,
    pub connection: String,
    pub tool: String,
    pub capability: String,
    pub created_ms: u64,
    pub status: Status,
    pub summary: String,
    pub preview: String,
    pub warnings: Vec<String>,
    pub can_allow_session: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct GrantView {
    pub id: String,
    pub connection: String,
    pub description: String,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn modified(path: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl Engine {
    /// `config_path` is watched, so changes made by the CLI apply at the next call.
    pub fn new(registry: Registry, config: Config, config_path: Option<PathBuf>, state: PathBuf, audit: Audit) -> Self {
        let calls = Semaphore::new(config.limits.concurrent_calls.max(1));
        let commands = Semaphore::new(config.limits.concurrent_commands.max(1));
        let loaded = Loaded { config: Arc::new(config), modified: config_path.as_deref().and_then(modified) };
        Self {
            inner: Arc::new(Inner {
                registry,
                config: RwLock::new(loaded),
                config_path,
                state,
                operations: Mutex::default(),
                grants: Mutex::default(),
                audit,
                paused: AtomicBool::new(false),
                calls,
                commands,
                revision: watch::Sender::new(0),
                counter: AtomicU64::new(0),
            }),
        }
    }

    /// Current configuration, re-read when the file changed. A broken file
    /// closes everything rather than keeping old permissions alive.
    pub fn config(&self) -> Arc<Config> {
        let inner = &self.inner;
        if let Some(path) = &inner.config_path {
            let now = modified(path);
            let stale = inner.config.read().unwrap_or_else(|e| e.into_inner()).modified != now;
            if stale {
                let config = Config::load(path).unwrap_or_else(|problem| {
                    eprintln!("{problem}. All access is closed until it is fixed.");
                    Config::default()
                });
                if !config.extensions {
                    inner.registry.stop();
                }
                *inner.config.write().unwrap_or_else(|e| e.into_inner()) = Loaded { config: Arc::new(config), modified: now };
                inner.changed();
            }
        }
        inner.config.read().unwrap_or_else(|e| e.into_inner()).config.clone()
    }

    pub fn tools(&self) -> Vec<ToolSpec> {
        let mut tools = self.inner.registry.available(&self.config());
        tools.push(wait_spec());
        tools
    }

    pub fn revision(&self) -> watch::Receiver<u64> {
        self.inner.revision.subscribe()
    }

    /// Log something a person did on the console.
    pub fn record(&self, event: &str, subject: &str) {
        let _ = self.inner.audit.record(event, "", json!({ "subject": subject }));
    }

    /// Tell the console that something outside the engine changed.
    pub fn touch(&self) {
        self.inner.changed();
    }

    pub fn state(&self) -> &std::path::Path {
        &self.inner.state
    }

    pub fn paused(&self) -> bool {
        self.inner.paused.load(Ordering::SeqCst)
    }

    /// The emergency stop: refuse new calls and cancel everything under way.
    pub fn set_paused(&self, paused: bool) {
        self.inner.paused.store(paused, Ordering::SeqCst);
        if paused {
            for operation in lock(&self.inner.operations).iter() {
                operation.cancel.cancel();
            }
            lock(&self.inner.grants).clear();
            self.inner.registry.stop();
        }
        let _ = self.inner.audit.record(if paused { "paused" } else { "resumed" }, "", json!({}));
        self.inner.changed();
    }

    /// Handle a call and wait for it, up to the inline limit.
    ///
    /// Dropping the returned future means that the client went away. That
    /// cancels the operation unless the client was already given its id.
    pub async fn submit(&self, connection: &str, call: ToolCall, options: SubmitOptions) -> Reply {
        match self.try_submit(connection, call, options).await {
            Ok(reply) => reply,
            Err(error) => Reply::error(&error),
        }
    }

    async fn try_submit(&self, connection: &str, call: ToolCall, options: SubmitOptions) -> Result<Reply, ToolError> {
        let config = self.config();
        if self.paused() {
            return Err(ToolError::new(ErrorCode::Paused, "The user paused WebGBT. Do not retry until they say so."));
        }
        if call.tool == WAIT_TOOL {
            return self.wait_call(connection, call.args).await;
        }
        let unknown = || ToolError::new(ErrorCode::UnknownTool, format!("There is no tool called '{}'.", display::shorten(&call.tool, 60)));
        let tool = self.inner.registry.get(&call.tool).ok_or_else(unknown)?;
        if !usable(tool.need(), &config) {
            return Err(ToolError::new(ErrorCode::NotPermitted, format!("'{}' is switched off for every opened folder.", call.tool)));
        }
        let key = sha256_hex(format!("{connection}\n{:?}\n{}\n{}", options.request_name, call.tool, canonical(&call.args)).as_bytes());
        if let Some(existing) = self.existing(&key, options.rerun) {
            return Ok(self.wait(existing, options.no_wait, 1).await);
        }

        let plan = {
            let (tool, config, args) = (tool.clone(), config.clone(), call.args);
            tokio::task::spawn_blocking(move || tool.plan(&config, args))
                .await
                .map_err(|_| ToolError::new(ErrorCode::Failed, "The tool failed while checking the request."))??
        };
        let verdict = evaluate(&config, &lock(&self.inner.grants), connection, &plan.capability, options.always_ask);
        if let Some(error) = verdict.denied() {
            let _ = self.inner.audit.record("refused", "", json!({ "connection": connection, "tool": call.tool, "reason": error.message }));
            return Err(error);
        }

        let (send, receive) = tokio::sync::oneshot::channel();
        let asking = verdict == Verdict::Ask;
        let operation = Arc::new(Operation {
            id: format!("op_{}", random_hex(12)),
            number: self.inner.counter.fetch_add(1, Ordering::Relaxed) + 1,
            connection: connection.to_string(),
            tool: call.tool,
            key,
            created_ms: crate::now_ms(),
            plan,
            always_ask: options.always_ask,
            phase: watch::Sender::new(Phase::new(if asking { Status::AwaitingApproval } else { Status::Running })),
            decision: Mutex::new(asking.then_some(send)),
            cancel: CancellationToken::new(),
            waiters: Mutex::new(0),
            detached: AtomicBool::new(options.no_wait),
            delivered: AtomicBool::new(false),
        });
        if let Some(existing) = self.enter(&operation, asking, options.rerun)? {
            return Ok(self.wait(existing, options.no_wait, 1).await);
        }
        if asking {
            self.note(&operation, "asked", json!({}));
        }
        self.inner.changed();
        tokio::spawn(drive(self.clone(), tool, operation.clone(), config, asking.then_some(receive)));
        Ok(self.wait(operation, options.no_wait, 1).await)
    }

    /// Add an operation, unless an identical one got in while this was planned.
    fn enter(&self, operation: &Arc<Operation>, asking: bool, rerun: bool) -> Result<Option<Arc<Operation>>, ToolError> {
        let mut operations = lock(&self.inner.operations);
        if let Some(existing) = find(&operations, &operation.key, rerun) {
            return Ok(Some(existing));
        }
        let waiting = |o: &&Arc<Operation>| o.connection == operation.connection && o.status() == Status::AwaitingApproval;
        if asking && operations.iter().filter(waiting).count() >= MAX_WAITING {
            return Err(ToolError::new(ErrorCode::Busy, "Too many requests are waiting for approval. Wait for the user."));
        }
        operations.push(operation.clone());
        forget_old(&mut operations);
        Ok(None)
    }

    fn existing(&self, key: &str, rerun: bool) -> Option<Arc<Operation>> {
        find(&lock(&self.inner.operations), key, rerun)
    }

    async fn wait(&self, operation: Arc<Operation>, no_wait: bool, from_line: usize) -> Reply {
        let limits = self.config().limits.clone();
        let mut phase = operation.phase.subscribe();
        if !no_wait {
            let mut waiter = Waiter::new(&operation);
            let _ = tokio::time::timeout(Duration::from_secs(limits.inline_wait_seconds), phase.wait_for(|p| p.status.is_final())).await;
            waiter.answered = true;
            if !operation.status().is_final() {
                operation.detached.store(true, Ordering::SeqCst);
            }
        }
        let current = operation.phase.borrow().clone();
        if current.status.is_final() && !no_wait {
            operation.delivered.store(true, Ordering::SeqCst);
        }
        reply(&operation, &current, from_line, limits.reply_bytes)
    }

    async fn wait_call(&self, connection: &str, args: Value) -> Result<Reply, ToolError> {
        #[derive(serde::Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Args {
            operation_id: String,
            #[serde(default)]
            from_line: usize,
        }
        let args: Args = serde_json::from_value(args).map_err(|e| ToolError::new(ErrorCode::InvalidArguments, e.to_string()))?;
        let operation = self
            .find(&args.operation_id)
            .filter(|o| o.connection == connection)
            .ok_or_else(|| ToolError::new(ErrorCode::NotFound, "There is no such operation. It may belong to an earlier session."))?;
        Ok(self.wait(operation, false, args.from_line.max(1)).await)
    }

    fn find(&self, id: &str) -> Option<Arc<Operation>> {
        lock(&self.inner.operations).iter().find(|o| o.id == id).cloned()
    }

    // ---- for the console only ----

    pub fn operations(&self) -> Vec<OperationView> {
        lock(&self.inner.operations).iter().map(|o| o.view()).collect()
    }

    /// Result as the relay shows it. Does not count as delivery to a client.
    pub fn result(&self, id: &str) -> Option<Reply> {
        let operation = self.find(id)?;
        let phase = operation.phase.borrow().clone();
        Some(reply(&operation, &phase, 1, self.config().limits.reply_bytes))
    }

    pub fn decide(&self, id: &str, decision: Decision) -> Result<(), String> {
        let operation = self.find(id).ok_or("This request is gone.")?;
        let grant = operation.grant(decision);
        if matches!(decision, Decision::Session | Decision::AllCommands) && grant.is_none() {
            return Err("This kind of request is approved one at a time.".into());
        }
        let sender = lock(&operation.decision).take().ok_or("This request was already answered or has expired.")?;
        sender.send(decision).map_err(|_| "This request has expired.".to_string())?;
        if let Some(grant) = grant {
            // Requests already waiting for the same permission need no second answer.
            for other in lock(&self.inner.operations).iter() {
                if !other.always_ask
                    && grant.covers(&other.connection, &other.plan.capability)
                    && let Some(sender) = lock(&other.decision).take()
                {
                    let _ = sender.send(Decision::Once);
                }
            }
        }
        Ok(())
    }

    pub fn cancel(&self, id: &str) -> Result<(), String> {
        self.find(id).ok_or("This request is gone.")?.cancel.cancel();
        Ok(())
    }

    pub fn grants(&self) -> Vec<GrantView> {
        lock(&self.inner.grants)
            .iter()
            .map(|grant| GrantView {
                id: grant.id.clone(),
                connection: grant.connection.clone(),
                description: match &grant.capability {
                    Capability::Read { root } => format!("read {root}"),
                    Capability::Write { root, .. } => format!("edit {root}"),
                    Capability::Command { cwd, argv, .. } => {
                        format!("run {} in {cwd}", argv.iter().map(|a| display::argument(a)).collect::<Vec<_>>().join(" "))
                    }
                    Capability::AnyCommand { root } => format!("run any command in {root}"),
                    Capability::ExtensionTool { tool, .. } => format!("use {tool}"),
                    other => other.kind().to_string(),
                },
            })
            .collect()
    }

    pub fn record_undo(&self, id: &str, done: bool) {
        let _ = self.inner.audit.record("undone", id, json!({ "done": done }));
        self.inner.changed();
    }

    pub fn revoke(&self, id: &str) {
        lock(&self.inner.grants).retain(|grant| grant.id != id);
        self.inner.changed();
    }

    fn note(&self, operation: &Operation, event: &str, extra: Value) {
        let mut details = json!({
            "connection": operation.connection,
            "tool": operation.tool,
            "capability": operation.plan.capability.kind(),
            "summary": redact::redact(&display::visible(&operation.plan.summary)).0,
        });
        if let (Some(details), Some(extra)) = (details.as_object_mut(), extra.as_object()) {
            details.extend(extra.clone());
        }
        if let Err(problem) = self.inner.audit.record(event, &operation.id, details) {
            eprintln!("{problem}");
        }
    }
}

impl Inner {
    fn changed(&self) {
        self.revision.send_modify(|revision| *revision += 1);
    }
}

/// Everything after submission runs here, independent of any connection.
async fn drive(
    engine: Engine,
    tool: Arc<dyn Tool>,
    operation: Arc<Operation>,
    config: Arc<Config>,
    asking: Option<tokio::sync::oneshot::Receiver<Decision>>,
) {
    let phase = match approve(&engine, &operation, &config, asking).await {
        Ok(()) => {
            // The log must hold the start before anything can happen.
            let started =
                engine.inner.audit.record("started", &operation.id, json!({ "connection": operation.connection, "tool": operation.tool }));
            match started {
                Err(problem) => Phase::failed(ErrorCode::Failed, problem),
                Ok(()) => {
                    let phase = run(&engine, tool, &operation, config).await;
                    engine.note(
                        &operation,
                        "finished",
                        json!({ "status": phase.status, "bytes": phase.text.len(), "redactions": phase.redactions }),
                    );
                    phase
                }
            }
        }
        Err(phase) => {
            engine.note(&operation, "not_run", json!({ "status": phase.status }));
            phase
        }
    };
    lock(&operation.decision).take();
    operation.phase.send_replace(phase);
    engine.inner.changed();
}

async fn approve(
    engine: &Engine,
    operation: &Operation,
    config: &Config,
    asking: Option<tokio::sync::oneshot::Receiver<Decision>>,
) -> Result<(), Phase> {
    let Some(asking) = asking else { return Ok(()) };
    let decision = tokio::select! {
        () = operation.cancel.cancelled() => return Err(Phase::ended(Status::Cancelled, "Cancelled before it was approved. Nothing was run.")),
        answer = tokio::time::timeout(Duration::from_secs(config.limits.approval_seconds), asking) => answer,
    };
    let decision = match decision {
        Ok(Ok(decision)) => decision,
        _ => return Err(Phase::ended(Status::Expired, "Nobody answered the approval request in time. Nothing was run.")),
    };
    engine.note(operation, "decided", json!({ "decision": decision }));
    if decision == Decision::Deny {
        return Err(Phase::ended(
            Status::Denied,
            "The user declined this. Do not try it again another way; ask them what they want instead.",
        ));
    }
    // The configuration may have changed while the card was open.
    let grants = lock(&engine.inner.grants).clone();
    if let Some(error) = evaluate(&engine.config(), &grants, &operation.connection, &operation.plan.capability, false).denied() {
        return Err(Phase::failed(error.code, error.message));
    }
    if engine.paused() {
        return Err(Phase::ended(Status::Cancelled, "WebGBT was paused. Nothing was run."));
    }
    if let Some(grant) = operation.grant(decision) {
        lock(&engine.inner.grants).push(grant);
    }
    operation.phase.send_modify(|phase| phase.status = Status::Running);
    engine.inner.changed();
    Ok(())
}

async fn run(engine: &Engine, tool: Arc<dyn Tool>, operation: &Arc<Operation>, config: Arc<Config>) -> Phase {
    let slots = match operation.plan.capability {
        Capability::Command { .. } => &engine.inner.commands,
        _ => &engine.inner.calls,
    };
    let cancelled = || Phase::ended(Status::Cancelled, "Cancelled.");
    let _slot = tokio::select! {
        () = operation.cancel.cancelled() => return cancelled(),
        slot = slots.acquire() => slot,
    };
    let context = Context {
        config,
        cancel: operation.cancel.clone(),
        state: engine.inner.state.clone(),
        operation_id: operation.id.clone(),
        outcome: Arc::new({
            let (engine, connection) = (engine.clone(), operation.connection.clone());
            move |id| engine.find(id).filter(|o| o.connection == connection).map(|o| o.status())
        }),
    };
    // A separate task, so that a panic in a tool becomes an error and not a hang.
    let task = tokio::spawn({
        let operation = operation.clone();
        async move { tool.run(context, &operation.plan).await }
    });
    let result = task.await;
    if operation.cancel.is_cancelled() {
        return cancelled();
    }
    match result {
        Err(_) => Phase::failed(ErrorCode::Failed, "The tool failed unexpectedly."),
        Ok(Err(error)) => Phase::failed(error.code, error.message),
        Ok(Ok(output)) => Phase::finished(output),
    }
}

impl Phase {
    fn new(status: Status) -> Self {
        Self { status, code: None, text: "".into(), shorten: Shorten::Fits, truncated: false, redactions: 0 }
    }
    fn ended(status: Status, text: &str) -> Self {
        Self { text: text.into(), ..Self::new(status) }
    }
    fn failed(code: ErrorCode, message: impl Into<String>) -> Self {
        let message = message.into();
        let (text, redactions) = redact::redact(&message);
        Self { code: Some(code), text: text.into(), redactions, ..Self::new(Status::Error) }
    }
    fn finished(output: Output) -> Self {
        let (text, more) = redact::redact(&output.text);
        Self {
            status: if output.ok { Status::Ok } else { Status::Error },
            code: (!output.ok).then_some(ErrorCode::Failed),
            text: text.into(),
            shorten: output.shorten,
            truncated: output.truncated,
            redactions: output.redactions + more,
        }
    }
}

impl Operation {
    fn status(&self) -> Status {
        self.phase.borrow().status
    }

    fn can_allow_session(&self) -> bool {
        !self.always_ask && can_grant(&self.plan.capability)
    }

    /// The lasting permission that an answer gives, if any.
    fn grant(&self, decision: Decision) -> Option<Grant> {
        let capability = match (decision, &self.plan.capability) {
            (Decision::Session, capability) => capability.clone(),
            (Decision::AllCommands, Capability::Command { root, .. }) => Capability::AnyCommand { root: root.clone() },
            _ => return None,
        };
        self.can_allow_session().then(|| Grant { id: random_hex(8), connection: self.connection.clone(), capability })
    }

    fn view(&self) -> OperationView {
        OperationView {
            id: self.id.clone(),
            number: self.number,
            connection: self.connection.clone(),
            tool: self.tool.clone(),
            capability: self.plan.capability.kind().into(),
            created_ms: self.created_ms,
            status: self.status(),
            summary: display::visible(&self.plan.summary),
            preview: display::visible(&self.plan.preview),
            warnings: self.plan.warnings.clone(),
            can_allow_session: self.can_allow_session(),
        }
    }
}

/// Counts a client that holds a connection open for an operation.
struct Waiter<'a> {
    operation: &'a Arc<Operation>,
    /// Set when the wait ended by itself, and not because the client left.
    answered: bool,
}

impl<'a> Waiter<'a> {
    fn new(operation: &'a Arc<Operation>) -> Self {
        *lock(&operation.waiters) += 1;
        Self { operation, answered: false }
    }
}

impl Drop for Waiter<'_> {
    fn drop(&mut self) {
        let mut waiters = lock(&self.operation.waiters);
        *waiters -= 1;
        let nobody_left = *waiters == 0 && !self.operation.detached.load(Ordering::SeqCst);
        if !self.answered && nobody_left && !self.operation.status().is_final() {
            self.operation.cancel.cancel();
        }
    }
}

fn find(operations: &[Arc<Operation>], key: &str, rerun: bool) -> Option<Arc<Operation>> {
    operations
        .iter()
        .rev()
        .find(|operation| {
            operation.key == key
                && match operation.status() {
                    Status::AwaitingApproval | Status::Running => !operation.cancel.is_cancelled(),
                    // Finished after its client had left: hand it over instead of running twice.
                    Status::Ok | Status::Error | Status::Denied => !rerun && !operation.delivered.load(Ordering::SeqCst),
                    Status::Cancelled | Status::Expired => false,
                }
        })
        .cloned()
}

fn forget_old(operations: &mut Vec<Arc<Operation>>) {
    let mut extra = operations.len().saturating_sub(KEPT);
    operations.retain(|operation| {
        let drop = extra > 0 && operation.status().is_final();
        extra -= usize::from(drop);
        !drop
    });
}

fn reply(operation: &Operation, phase: &Phase, from_line: usize, max_bytes: usize) -> Reply {
    let mut truncated = phase.truncated;
    let text = match phase.status {
        Status::AwaitingApproval => format!(
            "Waiting for the user to approve this on their computer. Do not repeat the call. Tell the user, then call {WAIT_TOOL} with this operation_id."
        ),
        Status::Running => format!(
            "Still running after {} s. Do not repeat the call. Call {WAIT_TOOL} with this operation_id. If it needs many more minutes, \
             end your turn and ask the user to write \"continue\"; the work goes on and the result is kept.",
            crate::now_ms().saturating_sub(operation.created_ms) / 1000
        ),
        _ if from_line > 1 => {
            let page = budget::page(&phase.text, from_line, usize::MAX, max_bytes);
            truncated = page.next_line.is_some();
            let mut text = page.text;
            if let Some(next) = page.next_line {
                text.push_str(&format!("[… continues, from_line={next} of {} …]\n", page.total_lines));
            }
            if text.is_empty() { format!("There is no line {from_line}; the output has {}.", page.total_lines) } else { text }
        }
        _ if phase.shorten == Shorten::HeadTail => {
            let (mut text, hidden) = budget::head_tail(&phase.text, max_bytes);
            truncated |= text.len() < phase.text.len();
            if let Some(line) = hidden {
                text.push_str(&format!(
                    "\n[To read the hidden part: {WAIT_TOOL} with operation_id \"{}\" and from_line {line}]",
                    operation.id
                ));
            }
            text
        }
        _ => phase.text.to_string(),
    };
    Reply {
        v: VERSION,
        status: phase.status,
        operation_id: Some(operation.id.clone()),
        code: phase.code,
        truncated,
        redactions: phase.redactions,
        text,
    }
}

/// Same meaning, same text, whatever order the model wrote the fields in.
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut fields: Vec<_> = map.iter().collect();
            fields.sort_by_key(|(name, _)| *name);
            let inner: Vec<String> = fields.into_iter().map(|(name, value)| format!("{}:{}", json!(name), canonical(value))).collect();
            format!("{{{}}}", inner.join(","))
        }
        Value::Array(items) => format!("[{}]", items.iter().map(canonical).collect::<Vec<_>>().join(",")),
        other => other.to_string(),
    }
}

fn wait_spec() -> ToolSpec {
    ToolSpec {
        name: WAIT_TOOL.into(),
        version: 1,
        title: "Wait for an operation".into(),
        description: "Get the result of a call that returned awaiting_approval or running, or more of a long output.".into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "operation_id": { "type": "string" },
                "from_line": { "type": "integer", "minimum": 1, "description": "Read the output from this line on" }
            },
            "required": ["operation_id"],
            "additionalProperties": false
        }),
        read_only: true,
        destructive: false,
    }
}
