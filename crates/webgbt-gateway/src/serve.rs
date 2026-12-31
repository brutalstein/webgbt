//! Two listeners on this computer: one for clients, one for the person.

use std::net::{Ipv4Addr, SocketAddr};
use std::sync::Arc;

use axum::body::Body;
use axum::extract::{Request, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use axum::routing::post;
use axum::{Extension, Json, Router};
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::streamable_http_server::{StreamableHttpServerConfig, StreamableHttpService};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;
use webgbt_core::audit::Audit;
use webgbt_core::{Config, Engine, Paths, SubmitOptions};
use webgbt_protocol::{Reply, ToolCall, ToolSpec};

use crate::clipboard::Clipboard;
use crate::console::Console;
use crate::mcp::{ConnectionName, McpServer};
use crate::tunnel::TunnelControl;

pub struct Running {
    pub engine: Engine,
    pub console: Arc<Console>,
    pub console_address: SocketAddr,
    pub mcp_address: SocketAddr,
    stop: CancellationToken,
    tasks: Vec<tokio::task::JoinHandle<()>>,
}

impl Running {
    /// Address that opens the console once.
    pub fn console_link(&self) -> String {
        format!("http://{}/#code={}", self.console_address, self.console.new_code())
    }

    pub async fn stop(self) {
        self.engine.set_paused(true);
        self.stop.cancel();
        for task in self.tasks {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(3), task).await;
        }
    }
}

pub async fn start(paths: &Paths) -> Result<Running, String> {
    let config = Config::load(&paths.config())?;
    let bind = async |port: u16, what: &str| {
        TcpListener::bind((Ipv4Addr::LOCALHOST, port))
            .await
            .map_err(|e| format!("The {what} port {port} is not free ({e}). Is WebGBT already running?"))
    };
    // Taking the ports first also makes sure that only one WebGBT writes the log.
    let console_listener = bind(config.server.console_port, "console").await?;
    let mcp_listener = bind(config.server.mcp_port, "MCP").await?;
    let console_address = console_listener.local_addr().map_err(|e| e.to_string())?;
    let mcp_address = mcp_listener.local_addr().map_err(|e| e.to_string())?;

    let mut registry = webgbt_tools::registry();
    let extensions = webgbt_extensions::register(&mut registry, &paths.state());
    let engine = Engine::new(registry, config, Some(paths.config()), paths.state(), Audit::open(&paths.audit())?);
    let tunnel = Arc::new(TunnelControl::new(engine.clone(), paths.clone()));
    let clipboard = Arc::new(Clipboard::new(engine.clone(), paths.clone()));
    let console =
        Arc::new(Console::new(engine.clone(), paths.clone(), tunnel.clone(), extensions, clipboard.clone(), console_address.port()));
    let stop = CancellationToken::new();
    clipboard.follow(stop.clone());
    let serve = |listener: TcpListener, router: Router| {
        let stop = stop.clone();
        tokio::spawn(async move {
            let _ = axum::serve(listener, router).with_graceful_shutdown(stop.cancelled_owned()).await;
        })
    };
    let tasks = vec![
        serve(console_listener, crate::console::router(console.clone())),
        serve(mcp_listener, mcp_router(engine.clone(), stop.clone())),
        tokio::spawn(tunnel.run(mcp_address.port(), stop.clone())),
    ];
    Ok(Running { engine, console, console_address, mcp_address, stop, tasks })
}

fn mcp_router(engine: Engine, stop: CancellationToken) -> Router {
    let config = StreamableHttpServerConfig::default()
        // Host and Origin are checked in `guard`, against settings that can change while running.
        .disable_allowed_hosts()
        .with_legacy_session_mode(false)
        .with_json_response(true)
        .with_cancellation_token(stop);
    let server = McpServer { backend: engine.clone() };
    let mcp: StreamableHttpService<_, LocalSessionManager> =
        StreamableHttpService::new(move || Ok(server.clone()), Default::default(), config);
    Router::new()
        .route_service("/mcp", mcp)
        .route("/bridge/tools", post(bridge_tools))
        .route("/bridge/call", post(bridge_call))
        .layer(axum::middleware::from_fn_with_state(engine.clone(), guard))
        .with_state(engine)
}

async fn bridge_tools(State(engine): State<Engine>) -> Json<Vec<ToolSpec>> {
    Json(engine.tools())
}

async fn bridge_call(
    State(engine): State<Engine>,
    Extension(connection): Extension<ConnectionName>,
    Json(call): Json<ToolCall>,
) -> Json<Reply> {
    Json(engine.submit(&connection.0, call, SubmitOptions::default()).await)
}

/// Every request to the MCP port passes here first.
async fn guard(State(engine): State<Engine>, mut request: Request, next: Next) -> Response {
    let config = engine.config();
    let refuse = |status: StatusCode, text: &'static str| (status, text).into_response();
    // Browsers always send Origin on such requests, and no web page has business here.
    if request.headers().contains_key(header::ORIGIN) {
        return refuse(StatusCode::FORBIDDEN, "Requests from web pages are not accepted.");
    }
    if !host_allowed(request.headers(), &config.server.public_hosts) {
        return refuse(StatusCode::MISDIRECTED_REQUEST, "Unknown host name. Allow a tunnel with `webgbt host add <name>`.");
    }
    let name = presented_key(request.headers()).and_then(|key| config.authenticate(key)).map(|c| c.name.clone());
    let Some(name) = name else {
        let mut response = refuse(StatusCode::UNAUTHORIZED, "A connection key is needed.");
        response.headers_mut().insert(header::WWW_AUTHENTICATE, header::HeaderValue::from_static("Bearer"));
        return response;
    };
    // The key must not travel further than this.
    request.headers_mut().remove(header::AUTHORIZATION);
    request.headers_mut().remove("x-webgbt-key");
    request.extensions_mut().insert(ConnectionName(name));
    next.run(request).await
}

fn presented_key(headers: &HeaderMap) -> Option<&str> {
    let bearer = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()).and_then(|v| {
        let (scheme, key) = v.split_once(' ')?;
        scheme.eq_ignore_ascii_case("bearer").then_some(key.trim())
    });
    // A tunnel adds its own header and may pass on an Authorization of the chat, which says nothing here.
    headers.get("x-webgbt-key").and_then(|v| v.to_str().ok()).map(str::trim).or(bearer)
}

/// Protects against DNS rebinding: a foreign name that points at this computer.
pub fn host_allowed(headers: &HeaderMap, public: &[String]) -> bool {
    let Some(host) = headers.get(header::HOST).and_then(|v| v.to_str().ok()) else { return false };
    let name = match host.rsplit_once(':') {
        Some((name, port)) if port.chars().all(|c| c.is_ascii_digit()) => name,
        _ => host,
    };
    matches!(name, "127.0.0.1" | "localhost") || public.iter().any(|allowed| allowed.eq_ignore_ascii_case(name))
}

pub(crate) fn plain(status: StatusCode, text: &str) -> Response {
    Response::builder().status(status).body(Body::from(text.to_string())).unwrap_or_default()
}
