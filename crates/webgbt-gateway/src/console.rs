//! The page on which a person approves requests and carries relay messages.
//! It is the only place that can approve anything.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use axum::extract::{Query, Request, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use webgbt_core::config::{Root, valid_name};
use webgbt_core::policy::Decision;
use webgbt_core::{Config, Engine, Paths, SubmitOptions, constant_time_eq, random_hex};
use webgbt_extensions::Hub;
use webgbt_protocol::{Reply, relay};

use crate::clipboard::Clipboard;
use crate::serve::{host_allowed, plain};
use crate::tunnel::TunnelControl;

const CODE_LIFETIME: Duration = Duration::from_secs(120);
pub(crate) const RELAY: &str = "relay";
const SHOWN_OPERATIONS: usize = 60;
const SHOWN_PLANS: usize = 4;

pub struct Console {
    engine: Engine,
    paths: Paths,
    tunnel: Arc<TunnelControl>,
    extensions: Arc<Hub>,
    clipboard: Arc<Clipboard>,
    port: u16,
    codes: Mutex<Vec<(String, Instant)>>,
    /// Secrets of open pages. Only ever in memory: a file could be read by a tool.
    sessions: Mutex<HashSet<String>>,
}

type Shared = State<Arc<Console>>;

impl Console {
    pub fn new(
        engine: Engine,
        paths: Paths,
        tunnel: Arc<TunnelControl>,
        extensions: Arc<Hub>,
        clipboard: Arc<Clipboard>,
        port: u16,
    ) -> Self {
        Self { engine, paths, tunnel, extensions, clipboard, port, codes: Mutex::default(), sessions: Mutex::default() }
    }

    /// A code that opens the console once, within two minutes.
    pub fn new_code(&self) -> String {
        let code = random_hex(16);
        let mut codes = self.codes.lock().unwrap_or_else(|e| e.into_inner());
        codes.retain(|(_, made)| made.elapsed() < CODE_LIFETIME);
        codes.push((code.clone(), Instant::now()));
        code
    }

    fn redeem(&self, code: &str) -> Option<String> {
        let mut codes = self.codes.lock().unwrap_or_else(|e| e.into_inner());
        let index = codes.iter().position(|(known, made)| constant_time_eq(known, code) && made.elapsed() < CODE_LIFETIME)?;
        codes.swap_remove(index);
        let session = random_hex(32);
        self.sessions.lock().unwrap_or_else(|e| e.into_inner()).insert(session.clone());
        Some(session)
    }

    fn knows(&self, session: &str) -> bool {
        self.sessions.lock().unwrap_or_else(|e| e.into_inner()).iter().any(|known| constant_time_eq(known, session))
    }
}

pub fn router(console: Arc<Console>) -> Router {
    let private = Router::new()
        .route("/api/state", get(state))
        .route("/api/decide", post(decide))
        .route("/api/cancel", post(cancel))
        .route("/api/revoke", post(revoke))
        .route("/api/pause", post(pause))
        .route("/api/undo", post(undo))
        .route("/api/tunnel", post(tunnel))
        .route("/api/extensions", post(extensions))
        .route("/api/full-access", post(full_access))
        .route("/api/clipboard", post(clipboard))
        .route("/api/primer", get(primer))
        .route("/api/relay", post(relay_submit))
        .route("/api/result", post(relay_result))
        .layer(axum::middleware::from_fn_with_state(console.clone(), signed_in));
    Router::new()
        .route("/", get(|| asset("text/html; charset=utf-8", include_str!("../web/index.html"))))
        .route("/app.js", get(|| asset("text/javascript; charset=utf-8", include_str!("../web/app.js"))))
        .route("/style.css", get(|| asset("text/css; charset=utf-8", include_str!("../web/style.css"))))
        .route("/api/session", post(open_session))
        .merge(private)
        .layer(axum::middleware::from_fn_with_state(console.clone(), local_only))
        .with_state(console)
}

async fn asset(kind: &'static str, body: &'static str) -> Response {
    ([(header::CONTENT_TYPE, kind)], body).into_response()
}

/// Refuse anything a foreign web page or host name could send, and lock down the page itself.
async fn local_only(State(console): Shared, request: Request, next: Next) -> Response {
    let own = [format!("http://127.0.0.1:{}", console.port), format!("http://localhost:{}", console.port)];
    let origin_ok = request.headers().get(header::ORIGIN).is_none_or(|origin| own.iter().any(|o| origin.as_bytes() == o.as_bytes()));
    if !host_allowed(request.headers(), &[]) || !origin_ok {
        return plain(StatusCode::FORBIDDEN, "The console answers only to this computer.");
    }
    let mut response = next.run(request).await;
    let policy = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src data:; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
    for (name, value) in [
        ("content-security-policy", policy),
        ("x-content-type-options", "nosniff"),
        ("referrer-policy", "no-referrer"),
        ("cache-control", "no-store"),
        ("cross-origin-opener-policy", "same-origin"),
        ("cross-origin-resource-policy", "same-origin"),
    ] {
        response.headers_mut().insert(name, HeaderValue::from_static(value));
    }
    response
}

async fn signed_in(State(console): Shared, request: Request, next: Next) -> Response {
    let session = request.headers().get("x-webgbt-console").and_then(|v| v.to_str().ok()).unwrap_or_default();
    if !console.knows(session) {
        return plain(StatusCode::UNAUTHORIZED, "Open the console from the WebGBT window.");
    }
    next.run(request).await
}

#[derive(Deserialize)]
struct Code {
    code: String,
}

async fn open_session(State(console): Shared, Json(body): Json<Code>) -> Response {
    match console.redeem(&body.code) {
        Some(session) => Json(json!({ "session": session })).into_response(),
        None => plain(StatusCode::UNAUTHORIZED, "This link was already used or is too old."),
    }
}

#[derive(Deserialize)]
struct Since {
    since: Option<u64>,
}

/// Answers at once when something changed since `since`, and otherwise waits for a change.
async fn state(State(console): Shared, Query(query): Query<Since>) -> Json<Value> {
    let mut revision = console.engine.revision();
    if let Some(since) = query.since {
        // The output of a running command grows without a revision.
        let busy = console.engine.operations().iter().any(|o| o.output.is_some());
        let patience = Duration::from_secs(if busy { 2 } else { 20 });
        let _ = tokio::time::timeout(patience, revision.wait_for(|now| *now != since)).await;
    }
    let config = console.engine.config();
    let number = *revision.borrow();
    let mut operations = console.engine.operations();
    let old = operations.len().saturating_sub(SHOWN_OPERATIONS);
    operations.drain(..old);
    Json(json!({
        "revision": number,
        "version": env!("CARGO_PKG_VERSION"),
        "paused": console.engine.paused(),
        "operations": operations,
        "grants": console.engine.grants(),
        "tunnel": console.tunnel.view(),
        "extensions": json!({ "on": config.extensions, "installed": installed(&console.extensions) }),
        "undoable": webgbt_tools::edit::undoable(console.engine.state()),
        "full_access": config.full_access,
        "clipboard": console.clipboard.view(),
        "plans": webgbt_tools::plan::recent(console.engine.state(), SHOWN_PLANS),
        "folders": named(&config).map(|r| json!({ "name": r.name, "path": r.path, "write": r.write, "commands": r.commands })).collect::<Vec<_>>(),
        "connections": config.connections.iter().map(|c| json!({ "name": c.name, "provider": c.provider })).collect::<Vec<_>>(),
    }))
}

fn answer(result: Result<(), String>) -> Response {
    match result {
        Ok(()) => Json(json!({})).into_response(),
        Err(problem) => plain(StatusCode::CONFLICT, &problem),
    }
}

#[derive(Deserialize)]
struct Decide {
    id: String,
    decision: Decision,
}

async fn decide(State(console): Shared, Json(body): Json<Decide>) -> Response {
    answer(console.engine.decide(&body.id, body.decision))
}

#[derive(Deserialize)]
struct Id {
    id: String,
}

async fn cancel(State(console): Shared, Json(body): Json<Id>) -> Response {
    answer(console.engine.cancel(&body.id))
}

async fn revoke(State(console): Shared, Json(body): Json<Id>) -> Response {
    console.engine.revoke(&body.id);
    answer(Ok(()))
}

async fn undo(State(console): Shared, Json(body): Json<Id>) -> Response {
    let result = webgbt_tools::edit::undo(&console.engine.config(), console.engine.state(), &body.id);
    console.engine.record_undo(&body.id, result.is_ok());
    answer(result.map(|_| ()))
}

#[derive(Deserialize)]
struct Pause {
    paused: bool,
}

async fn pause(State(console): Shared, Json(body): Json<Pause>) -> Response {
    console.engine.set_paused(body.paused);
    answer(Ok(()))
}

/// Without an id the tunnel is closed and its key deleted.
#[derive(Deserialize)]
struct TunnelSettings {
    id: Option<String>,
    #[serde(default)]
    key: String,
}

async fn tunnel(State(console): Shared, Json(body): Json<TunnelSettings>) -> Response {
    answer(match body.id {
        Some(id) => console.tunnel.connect(&id, &body.key),
        None => console.tunnel.disconnect(),
    })
}

fn installed(hub: &Hub) -> Vec<Value> {
    let view = |e: webgbt_extensions::store::Extension| {
        json!({
            "name": e.name, "source": e.source, "commit": e.commit, "enabled": e.enabled, "running": hub.running(&e.name),
            "tools": e.tools.len(), "skills": e.skills.len(),
        })
    };
    hub.store.list().into_iter().map(view).collect()
}

#[derive(Deserialize)]
struct Extending {
    on: Option<bool>,
    remove: Option<String>,
}

/// Switch extensions on or off, or remove one.
async fn extensions(State(console): Shared, Json(body): Json<Extending>) -> Response {
    let change = async {
        if let Some(on) = body.on {
            let mut config = Config::load(&console.paths.config())?;
            config.extensions = on;
            config.save(&console.paths.config())?;
            if !on {
                console.extensions.stop(None);
            }
        }
        if let Some(name) = body.remove {
            console.extensions.stop(Some(&name));
            // Windows lets go of the files only once the programs have ended.
            tokio::time::sleep(Duration::from_millis(300)).await;
            console.extensions.store.remove(&name)?;
            console.engine.record("extension_removed", &name);
        }
        Ok(())
    };
    let result = change.await;
    console.engine.touch();
    answer(result)
}

/// The folders a person opened. With full access the drives stand beside them.
fn named(config: &Config) -> impl Iterator<Item = &Root> {
    config.roots.iter().filter(|root| valid_name(&root.name).is_ok())
}

#[derive(Deserialize)]
struct Switch {
    on: bool,
}

async fn full_access(State(console): Shared, Json(body): Json<Switch>) -> Response {
    let result = change(&console, |config| config.full_access = body.on);
    if result.is_ok() {
        console.engine.record(if body.on { "full_access_on" } else { "full_access_off" }, "");
    }
    answer(result)
}

async fn clipboard(State(console): Shared, Json(body): Json<Switch>) -> Response {
    answer(change(&console, |config| config.clipboard = body.on))
}

fn change(console: &Console, edit: impl FnOnce(&mut Config)) -> Result<(), String> {
    let mut config = Config::load(&console.paths.config())?;
    edit(&mut config);
    config.save(&console.paths.config())?;
    console.engine.touch();
    Ok(())
}

async fn primer(State(console): Shared) -> Json<Value> {
    let config = console.engine.config();
    let code = config.clipboard.then(|| console.clipboard.code().ok()).flatten();
    let names: Vec<String> = named(&config).map(|r| r.name.clone()).collect();
    Json(json!({ "text": relay::primer(&console.engine.tools(), &names, config.full_access, code.as_deref()) }))
}

#[derive(Deserialize)]
struct RelayText {
    text: String,
    #[serde(default)]
    rerun: bool,
}

/// Take a pasted message and turn its requests into operations that wait for approval.
async fn relay_submit(State(console): Shared, Json(body): Json<RelayText>) -> Response {
    let requests = match relay::parse(&body.text) {
        Ok(requests) => requests,
        Err(problem) => return plain(StatusCode::BAD_REQUEST, &problem.0),
    };
    let mut items = Vec::new();
    for request in requests {
        let options =
            SubmitOptions { always_ask: true, no_wait: true, rerun: body.rerun, request_name: Some(request.id.clone()), reply_bytes: None };
        let reply = console.engine.submit(RELAY, request.call(), options).await;
        items.push(item(&request.id, &reply));
    }
    Json(json!({ "items": items })).into_response()
}

fn item(id: &str, reply: &Reply) -> Value {
    json!({
        "id": id,
        "operation": reply.operation_id,
        "status": reply.status,
        "text": reply.status.is_final().then(|| relay::render_result(id, reply)),
    })
}

#[derive(Deserialize)]
struct ResultOf {
    id: String,
    operation: String,
}

async fn relay_result(State(console): Shared, Json(body): Json<ResultOf>) -> Response {
    match console.engine.result(&body.operation) {
        Some(reply) => Json(item(&body.id, &reply)).into_response(),
        None => plain(StatusCode::NOT_FOUND, "This result is gone."),
    }
}
