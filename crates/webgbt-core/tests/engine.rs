//! Life of an operation, with a scripted tool in place of real files and commands.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use serde_json::{Value, json};
use webgbt_core::audit::{self, Audit};
use webgbt_core::config::{Limits, Root};
use webgbt_core::policy::Decision;
use webgbt_core::registry::Registry;
use webgbt_core::tool::{Capability, Context, Need, Output, Plan, RunFuture, Shorten, Tool};
use webgbt_core::{Config, Engine, SubmitOptions};
use webgbt_protocol::{ErrorCode, Reply, Status, ToolCall, ToolError, ToolSpec};

/// Runs for `ms`, counting starts and cancellations.
struct Scripted {
    starts: Arc<AtomicU32>,
    cancels: Arc<AtomicU32>,
}

impl Tool for Scripted {
    fn spec(&self) -> ToolSpec {
        ToolSpec {
            name: "work".into(),
            version: 1,
            title: "Work".into(),
            description: "Test tool".into(),
            input_schema: json!({}),
            read_only: false,
            destructive: true,
        }
    }
    fn need(&self) -> Need {
        Need::Command
    }
    fn plan(&self, _: &Arc<Config>, args: Value) -> Result<Plan, ToolError> {
        if args["panic_in_plan"] == true {
            panic!("plan");
        }
        Ok(Plan {
            capability: Capability::Command { root: "demo".into(), cwd: "demo".into(), argv: vec![args.to_string()] },
            summary: "work".into(),
            preview: String::new(),
            warnings: vec![],
            data: Box::new(args),
        })
    }
    fn run<'a>(&'a self, context: Context, plan: &'a Plan) -> RunFuture<'a> {
        Box::pin(async move {
            self.starts.fetch_add(1, Ordering::SeqCst);
            let args: &Value = plan.data.downcast_ref().unwrap();
            assert!(args["panic"] != true, "scripted panic");
            tokio::select! {
                () = tokio::time::sleep(Duration::from_millis(args["ms"].as_u64().unwrap_or(0))) => {}
                () = context.cancel.cancelled() => { self.cancels.fetch_add(1, Ordering::SeqCst); }
            }
            let text = args["text"].as_str().map_or_else(|| "done".to_string(), String::from);
            Ok(Output { ok: true, text, shorten: Shorten::HeadTail, truncated: false, redactions: 0 })
        })
    }
}

struct Bench {
    engine: Engine,
    starts: Arc<AtomicU32>,
    cancels: Arc<AtomicU32>,
    dir: tempfile::TempDir,
}

fn bench(limits: Limits) -> Bench {
    let dir = tempfile::tempdir().unwrap();
    let (starts, cancels) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(0)));
    let mut registry = Registry::default();
    registry.register(Scripted { starts: starts.clone(), cancels: cancels.clone() });
    let config = Config {
        limits,
        roots: vec![Root { name: "demo".into(), path: dir.path().into(), write: false, commands: true }],
        ..Config::default()
    };
    let engine = Engine::new(registry, config, None, dir.path().into(), Audit::open(&dir.path().join("audit.jsonl")).unwrap());
    Bench { engine, starts, cancels, dir }
}

fn quick() -> Limits {
    Limits { inline_wait_seconds: 1, approval_seconds: 2, ..Limits::default() }
}

impl Bench {
    fn submit(&self, args: Value) -> tokio::task::JoinHandle<Reply> {
        self.submit_as("a", args)
    }
    fn submit_as(&self, connection: &'static str, args: Value) -> tokio::task::JoinHandle<Reply> {
        let engine = self.engine.clone();
        tokio::spawn(async move { engine.submit(connection, ToolCall { tool: "work".into(), args }, SubmitOptions::default()).await })
    }
    async fn pending(&self, count: usize) -> Vec<String> {
        for _ in 0..200 {
            let ids: Vec<String> =
                self.engine.operations().into_iter().filter(|o| o.status == Status::AwaitingApproval).map(|o| o.id).collect();
            if ids.len() == count {
                return ids;
            }
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        panic!("never saw {count} waiting requests");
    }
    async fn collect(&self, connection: &str, id: &str) -> Reply {
        let call = ToolCall { tool: "wait_operation".into(), args: json!({ "operation_id": id }) };
        self.engine.submit(connection, call, SubmitOptions::default()).await
    }
    fn starts(&self) -> u32 {
        self.starts.load(Ordering::SeqCst)
    }
}

#[tokio::test]
async fn nothing_runs_before_the_answer_and_a_refusal_runs_nothing() {
    let b = bench(Limits::default());
    let call = b.submit(json!({"n": 1}));
    let id = b.pending(1).await.remove(0);
    assert_eq!(b.starts(), 0);
    b.engine.decide(&id, Decision::Deny).unwrap();
    assert_eq!(call.await.unwrap().status, Status::Denied);
    assert_eq!(b.starts(), 0);
    assert!(b.engine.decide(&id, Decision::Once).is_err(), "an answer cannot be changed afterwards");
}

#[tokio::test]
async fn an_answer_for_once_is_used_up_but_a_session_answer_is_not() {
    let b = bench(Limits::default());
    for decision in [Decision::Once, Decision::Session] {
        let call = b.submit(json!({"n": 1}));
        let id = b.pending(1).await.remove(0);
        b.engine.decide(&id, decision).unwrap();
        assert_eq!(call.await.unwrap().status, Status::Ok);
    }
    assert_eq!(b.submit(json!({"n": 1})).await.unwrap().status, Status::Ok, "covered by the session answer");
    b.submit(json!({"n": 2}));
    b.pending(1).await;
    b.submit_as("b", json!({"n": 1}));
    b.pending(2).await;
}

#[tokio::test]
async fn one_session_answer_settles_identical_permissions_already_waiting() {
    let b = bench(Limits::default());
    let first = b.submit(json!({"n": 1}));
    let id = b.pending(1).await.remove(0);
    let other = b.submit_as("b", json!({"n": 1}));
    b.pending(2).await;
    b.engine.decide(&id, Decision::Session).unwrap();
    first.await.unwrap();
    b.pending(1).await;
    assert!(!other.is_finished(), "another connection still has to ask");
}

#[tokio::test]
async fn identical_calls_share_one_run() {
    let b = bench(Limits::default());
    let calls = [b.submit(json!({"x": 1, "ms": 50})), b.submit(json!({"ms": 50, "x": 1})), b.submit(json!({"x": 1, "ms": 50}))];
    let id = b.pending(1).await.remove(0);
    tokio::time::sleep(Duration::from_millis(30)).await;
    b.engine.decide(&id, Decision::Once).unwrap();
    for call in calls {
        assert_eq!(call.await.unwrap().operation_id.as_deref(), Some(id.as_str()));
    }
    assert_eq!(b.starts(), 1);
}

#[tokio::test]
async fn a_slow_call_becomes_an_operation_and_a_repeat_does_not_run_it_again() {
    let b = bench(quick());
    let call = b.submit(json!({"ms": 1300}));
    let id = b.pending(1).await.remove(0);
    b.engine.decide(&id, Decision::Once).unwrap();
    let early = call.await.unwrap();
    assert_eq!((early.status, early.operation_id.as_deref()), (Status::Running, Some(id.as_str())));
    tokio::time::sleep(Duration::from_millis(600)).await;
    // The client never heard the outcome and repeats the call.
    let repeat = b.submit(json!({"ms": 1300})).await.unwrap();
    assert_eq!((repeat.status, repeat.text.as_str()), (Status::Ok, "done"));
    assert_eq!(b.starts(), 1);
    // Now it was delivered, so the same call is a new request.
    b.submit(json!({"ms": 1300}));
    b.pending(1).await;
}

#[tokio::test]
async fn a_client_that_leaves_cancels_its_call_but_not_a_detached_one() {
    let b = bench(quick());
    let call = b.submit(json!({"ms": 5000}));
    let id = b.pending(1).await.remove(0);
    b.engine.decide(&id, Decision::Session).unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    call.abort();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(b.cancels.load(Ordering::SeqCst), 1);

    let detached = b.submit(json!({"ms": 5000})).await.unwrap();
    assert_eq!(detached.status, Status::Running);
    let engine = b.engine.clone();
    let waiting = tokio::spawn(async move {
        let call = ToolCall { tool: "wait_operation".into(), args: json!({ "operation_id": detached.operation_id }) };
        engine.submit("a", call, SubmitOptions::default()).await
    });
    tokio::time::sleep(Duration::from_millis(50)).await;
    waiting.abort();
    tokio::time::sleep(Duration::from_millis(50)).await;
    assert_eq!(b.cancels.load(Ordering::SeqCst), 1, "it had been given an id");
}

#[tokio::test]
async fn one_of_two_waiting_clients_may_leave() {
    let b = bench(Limits::default());
    let (first, second) = (b.submit(json!({"ms": 200})), b.submit(json!({"ms": 200})));
    let id = b.pending(1).await.remove(0);
    tokio::time::sleep(Duration::from_millis(30)).await;
    first.abort();
    b.engine.decide(&id, Decision::Once).unwrap();
    assert_eq!(second.await.unwrap().status, Status::Ok);
}

#[tokio::test]
async fn an_unanswered_request_expires() {
    let b = bench(quick());
    let early = b.submit(json!({})).await.unwrap();
    assert_eq!(early.status, Status::AwaitingApproval);
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(b.collect("a", &early.operation_id.unwrap()).await.status, Status::Expired);
    assert_eq!(b.starts(), 0);
}

#[tokio::test]
async fn results_belong_to_the_connection_that_asked() {
    let b = bench(quick());
    let early = b.submit(json!({})).await.unwrap();
    let id = early.operation_id.unwrap();
    assert_eq!(b.collect("b", &id).await.code, Some(ErrorCode::NotFound));
    b.engine.decide(&id, Decision::Once).unwrap();
    assert_eq!(b.collect("a", &id).await.status, Status::Ok);
}

#[tokio::test]
async fn pausing_stops_running_waiting_and_new_calls_and_forgets_grants() {
    let b = bench(Limits::default());
    let running = b.submit(json!({"ms": 5000}));
    let id = b.pending(1).await.remove(0);
    b.engine.decide(&id, Decision::Session).unwrap();
    b.pending(0).await;
    let waiting = b.submit(json!({"n": 9}));
    b.pending(1).await;
    b.engine.set_paused(true);
    assert_eq!(running.await.unwrap().status, Status::Cancelled);
    assert_eq!(waiting.await.unwrap().status, Status::Cancelled);
    assert_eq!(b.submit(json!({})).await.unwrap().code, Some(ErrorCode::Paused));
    b.engine.set_paused(false);
    assert!(b.engine.grants().is_empty());
}

#[tokio::test]
async fn a_panic_in_a_tool_is_an_error_and_not_a_crash() {
    let b = bench(Limits::default());
    assert_eq!(b.submit(json!({"panic_in_plan": true})).await.unwrap().code, Some(ErrorCode::Failed));
    let call = b.submit(json!({"panic": true}));
    let id = b.pending(1).await.remove(0);
    b.engine.decide(&id, Decision::Once).unwrap();
    assert_eq!(call.await.unwrap().code, Some(ErrorCode::Failed));
}

#[tokio::test]
async fn a_flood_of_requests_is_refused() {
    let b = bench(Limits::default());
    for n in 0..40 {
        b.submit(json!({ "n": n }));
    }
    b.pending(40).await;
    assert_eq!(b.submit(json!({"n": 99})).await.unwrap().code, Some(ErrorCode::Busy));
}

#[tokio::test]
async fn long_output_is_cut_and_the_rest_can_be_fetched() {
    let b = bench(Limits { reply_bytes: 1000, ..Limits::default() });
    let text: String = (1..=500).map(|i| format!("row {i}\n")).collect();
    let call = b.submit(json!({ "text": text }));
    let id = b.pending(1).await.remove(0);
    b.engine.decide(&id, Decision::Once).unwrap();
    let first = call.await.unwrap();
    assert!(first.truncated && first.text.contains("row 500") && !first.text.contains("row 250\n"));
    let more = ToolCall { tool: "wait_operation".into(), args: json!({"operation_id": id, "from_line": 250}) };
    let more = b.engine.submit("a", more, SubmitOptions::default()).await;
    assert!(more.text.starts_with("row 250\n") && more.text.contains("from_line="));
}

#[tokio::test]
async fn the_log_tells_the_story_and_verifies() {
    let b = bench(Limits::default());
    let call = b.submit(json!({"text": "very private output"}));
    let id = b.pending(1).await.remove(0);
    b.engine.decide(&id, Decision::Once).unwrap();
    call.await.unwrap();
    let path = b.dir.path().join("audit.jsonl");
    let text = std::fs::read_to_string(&path).unwrap();
    let events: Vec<String> =
        text.lines().map(|l| serde_json::from_str::<Value>(l).unwrap()["entry"]["event"].as_str().unwrap().to_string()).collect();
    assert_eq!(events, ["asked", "decided", "started", "finished"]);
    assert!(!text.contains("very private output"));
    assert!(audit::verify(&path).unwrap().unfinished.is_empty());
}

#[tokio::test]
async fn a_changed_or_broken_configuration_takes_effect_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("config.toml");
    let mut config = Config::default();
    config.roots.push(Root { name: "demo".into(), path: dir.path().into(), write: false, commands: true });
    config.save(&path).unwrap();
    let mut registry = Registry::default();
    registry.register(Scripted { starts: Arc::default(), cancels: Arc::default() });
    let engine = Engine::new(registry, config.clone(), Some(path.clone()), dir.path().into(), Audit::open(&dir.path().join("a")).unwrap());
    let offered = |name: &str| engine.tools().iter().any(|tool| tool.name == name);
    assert!(offered("work") && offered("run_many"));
    config.roots[0].commands = false;
    std::thread::sleep(Duration::from_millis(20));
    config.save(&path).unwrap();
    assert!(!offered("work") && !offered("run_many") && offered("read_many"));
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(&path, "nonsense").unwrap();
    assert!(engine.config().roots.is_empty());
}

fn many(calls: &[Value]) -> ToolCall {
    let calls: Vec<Value> = calls.iter().map(|args| json!({ "tool": "work", "args": args })).collect();
    ToolCall { tool: "run_many".into(), args: json!({ "calls": calls }) }
}

fn own_tool(name: &str, args: Value) -> ToolCall {
    ToolCall { tool: name.into(), args }
}

/// A bench on which nothing asks.
fn open_bench(limits: Limits) -> Bench {
    let b = bench(limits.clone());
    let mut registry = Registry::default();
    registry.register(Scripted { starts: b.starts.clone(), cancels: b.cancels.clone() });
    let root = Root { name: "demo".into(), path: b.dir.path().into(), write: true, commands: true };
    let config = Config { full_access: true, limits, roots: vec![root], ..Config::default() };
    let engine = Engine::new(registry, config, None, b.dir.path().into(), Audit::open(&b.dir.path().join("open")).unwrap());
    Bench { engine, ..b }
}

#[tokio::test]
async fn a_batch_runs_side_by_side_and_answers_in_order() {
    let b = open_bench(Limits::default());
    let calls: Vec<Value> = (0..8).map(|n| json!({ "ms": 300, "text": format!("answer {n}") })).collect();
    let begun = std::time::Instant::now();
    let reply = b.engine.submit("a", many(&calls), SubmitOptions::default()).await;
    assert!(begun.elapsed() < Duration::from_millis(1500), "{:?}", begun.elapsed());
    assert_eq!(reply.status, Status::Ok, "{}", reply.text);
    let places: Vec<usize> = (0..8).map(|n| reply.text.find(&format!("answer {n}")).unwrap()).collect();
    assert!(places.is_sorted());
    assert_eq!(b.starts.load(Ordering::SeqCst), 8);
}

#[tokio::test]
async fn one_failure_in_a_batch_leaves_the_others_alone() {
    let b = open_bench(Limits::default());
    let reply = b
        .engine
        .submit("a", many(&[json!({"panic": true}), json!({"text": "fine"}), json!({"panic_in_plan": true})]), SubmitOptions::default())
        .await;
    assert_eq!(reply.status, Status::Ok);
    assert!(
        reply.text.contains("## 1. work: error") && reply.text.contains("fine") && reply.text.contains("## 3. work: error"),
        "{}",
        reply.text
    );
}

#[tokio::test]
async fn a_batch_asks_for_each_of_its_calls() {
    let b = bench(Limits::default());
    let engine = b.engine.clone();
    let batch = tokio::spawn(async move { engine.submit("a", many(&[json!({"n": 1}), json!({"n": 2})]), SubmitOptions::default()).await });
    let ids = b.pending(2).await;
    assert_eq!(b.starts.load(Ordering::SeqCst), 0);
    b.engine.decide(&ids[0], Decision::Once).unwrap();
    b.engine.decide(&ids[1], Decision::Deny).unwrap();
    let reply = batch.await.unwrap();
    assert!(reply.text.contains(": ok") && reply.text.contains(": denied"), "{}", reply.text);
    assert_eq!(b.starts.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_batch_cannot_hold_batches_or_call_itself_reading() {
    let b = open_bench(Limits::default());
    let submit = async |tool: &str, inner: &str| {
        let call = own_tool(tool, json!({ "calls": [{ "tool": "work", "args": {} }, { "tool": inner, "args": {} }] }));
        b.engine.submit("a", call, SubmitOptions::default()).await.code
    };
    assert_eq!(submit("run_many", "run_many").await, Some(ErrorCode::InvalidArguments));
    assert_eq!(submit("run_many", "stop_operation").await, Some(ErrorCode::InvalidArguments));
    assert_eq!(submit("read_many", "work").await, Some(ErrorCode::InvalidArguments));
    assert_eq!(b.starts.load(Ordering::SeqCst), 0, "a refused batch starts nothing");
}

#[tokio::test]
async fn a_long_batch_shows_what_is_ready_and_can_be_stopped() {
    let b = open_bench(Limits { inline_wait_seconds: 1, ..Limits::default() });
    let calls = many(&[json!({"text": "early"}), json!({"ms": 60_000})]);
    let first = b.engine.submit("a", calls, SubmitOptions::default()).await;
    assert_eq!(first.status, Status::Running);
    assert!(first.text.contains("early") && first.text.contains("## 2. work: running"), "{}", first.text);

    let id = first.operation_id.unwrap();
    let other = b.engine.submit("b", own_tool("stop_operation", json!({"operation_id": id})), SubmitOptions::default()).await;
    assert_eq!(other.code, Some(ErrorCode::NotFound), "another connection cannot stop it");
    let list = b.engine.submit("a", own_tool("list_operations", json!({})), SubmitOptions::default()).await;
    assert!(list.text.starts_with("2 under way") && list.text.contains(&id), "{}", list.text);
    let stopped = b.engine.submit("a", own_tool("stop_operation", json!({"operation_id": id})), SubmitOptions::default()).await;
    assert_eq!(stopped.status, Status::Ok);
    for _ in 0..100 {
        if b.cancels.load(Ordering::SeqCst) == 1 {
            return;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    panic!("the call inside the batch was not stopped");
}
