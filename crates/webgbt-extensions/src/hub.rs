//! Starts the MCP servers of extensions when they are needed and ends them with WebGBT.

use std::collections::{HashMap, VecDeque};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rmcp::model::{CallToolRequestParams, CallToolResult, ClientCapabilities, ClientConfig, Implementation, JsonObject};
use rmcp::service::{RoleClient, RunningService};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio_util::sync::CancellationToken;
use webgbt_core::config::Root;
use webgbt_core::{Config, display};
use webgbt_protocol::{ErrorCode, ToolError};
use webgbt_tools::command::CommandPlan;

use crate::store::{Extension, KnownTool, Server, Store};

/// The first start may download packages.
const START: Duration = Duration::from_secs(240);
const LOG_LINES: usize = 15;

/// One running server. Dropping it ends the program and everything it started.
pub struct Live {
    service: RunningService<RoleClient, ClientConfig>,
    pub tools: Vec<KnownTool>,
    log: Arc<Mutex<VecDeque<String>>>,
    end: CancellationToken,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.end.cancel();
    }
}

type Slot = Arc<tokio::sync::Mutex<Option<Arc<Live>>>>;

pub struct Hub {
    pub store: Store,
    /// Schemes git may use. Only tests allow more than https.
    pub schemes: &'static str,
    slots: Mutex<HashMap<(String, String), Slot>>,
    ends: Mutex<Vec<(String, CancellationToken)>>,
}

impl Hub {
    pub fn new(store: Store, schemes: &'static str) -> Self {
        Self { store, schemes, slots: Mutex::default(), ends: Mutex::default() }
    }

    /// The running server, started now if necessary.
    pub async fn server(
        &self,
        config: &Config,
        extension: &Extension,
        server: &Server,
        cancel: &CancellationToken,
    ) -> Result<Arc<Live>, ToolError> {
        let slot = {
            let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            slots.entry((extension.name.clone(), server.name.clone())).or_default().clone()
        };
        let mut slot = slot.lock().await;
        if let Some(live) =
            slot.as_ref().filter(|live| !live.end.is_cancelled() && !live.service.is_closed() && !live.service.is_transport_closed())
        {
            return Ok(live.clone());
        }
        *slot = None;
        let live = Arc::new(self.start(config, extension, server, cancel).await?);
        *slot = Some(live.clone());
        Ok(live)
    }

    async fn start(&self, config: &Config, extension: &Extension, server: &Server, cancel: &CancellationToken) -> Result<Live, ToolError> {
        let failed = |text: String| ToolError::new(ErrorCode::Failed, text);
        let plan = self.command(config, extension, server)?;
        let mut child = plan.spawn(Stdio::piped(), Stdio::piped(), Stdio::piped())?;
        let (Some(input), Some(output), Some(errors)) = (child.stdin().take(), child.stdout().take(), child.stderr().take()) else {
            return Err(failed("The server could not be connected.".into()));
        };
        let log = Arc::new(Mutex::new(VecDeque::new()));
        tokio::spawn({
            let log = log.clone();
            async move {
                let mut lines = BufReader::new(errors).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let mut log = log.lock().unwrap_or_else(|e| e.into_inner());
                    log.push_back(display::shorten(&line, 300));
                    if log.len() > LOG_LINES {
                        log.pop_front();
                    }
                }
            }
        });
        // One task owns the program, so that every way to end goes through here.
        let end = CancellationToken::new();
        let guard = end.clone().drop_guard();
        {
            let mut ends = self.ends.lock().unwrap_or_else(|e| e.into_inner());
            ends.retain(|(_, end)| !end.is_cancelled());
            ends.push((extension.name.clone(), end.clone()));
        }
        tokio::spawn({
            let end = end.clone();
            async move {
                tokio::select! {
                    () = end.cancelled() => {}
                    _ = child.inner_mut().wait() => {}
                }
                let _ = child.start_kill();
                let _ = tokio::time::timeout(Duration::from_secs(5), child.inner_mut().wait()).await;
                end.cancel();
            }
        });

        let info = ClientConfig::new(ClientCapabilities::default(), Implementation::new("webgbt", env!("CARGO_PKG_VERSION")));
        let ready = async {
            let service = rmcp::service::serve_client(info, (output, input)).await.map_err(|e| e.to_string())?;
            let tools = service.list_all_tools().await.map_err(|e| e.to_string())?;
            Ok::<_, String>((service, tools))
        };
        let problem = tokio::select! {
            ready = tokio::time::timeout(START, ready) => match ready {
                Ok(Ok((service, tools))) => {
                    guard.disarm();
                    let tools = tools.into_iter().map(|tool| known(&server.name, tool)).collect();
                    return Ok(Live { service, tools, log, end });
                }
                Ok(Err(problem)) => problem,
                Err(_) => format!("no answer in {} s", START.as_secs()),
            },
            () = cancel.cancelled() => "cancelled".into(),
        };
        // What the program wrote last usually names the cause.
        tokio::time::sleep(Duration::from_millis(200)).await;
        Err(failed(format!("The server '{}' did not start: {problem}{}", server.name, last_lines(&log))))
    }

    /// The command of a server with everything filled in.
    pub fn command(&self, config: &Config, extension: &Extension, server: &Server) -> Result<CommandPlan, ToolError> {
        let base = self.store.base(extension);
        let mut missing = Vec::new();
        let mut fill = |text: &str| expand(text, &base, config, &mut missing);
        let program = fill(&server.program);
        let args = server.args.iter().map(|a| fill(a)).collect();
        let env: Vec<_> = server.env.iter().map(|(name, value)| (name.into(), fill(value).into())).collect();
        if !missing.is_empty() {
            missing.dedup();
            return Err(ToolError::new(
                ErrorCode::NotFound,
                format!(
                    "The server '{}' needs {}. The user has to set it in the window where WebGBT starts, then start WebGBT again. Never ask for its value in the chat.",
                    server.name,
                    missing.join(", ")
                ),
            ));
        }
        let root = Root { name: extension.name.clone(), path: base.clone(), write: false, commands: true };
        let mut plan = CommandPlan::new(&program, args, &base, &root, START, &config.limits.env_pass)?;
        plan.env.extend(env);
        Ok(plan)
    }

    /// End the servers of one extension, or all of them.
    pub fn stop(&self, name: Option<&str>) {
        for (owner, end) in self.ends.lock().unwrap_or_else(|e| e.into_inner()).iter() {
            if name.is_none_or(|name| name == owner) {
                end.cancel();
            }
        }
    }

    pub fn running(&self, name: &str) -> usize {
        self.ends.lock().unwrap_or_else(|e| e.into_inner()).iter().filter(|(owner, end)| owner == name && !end.is_cancelled()).count()
    }
}

impl Live {
    pub async fn call(&self, tool: &str, arguments: JsonObject) -> Result<CallToolResult, ToolError> {
        // Dropping this future tells the server that the call was cancelled.
        self.service
            .peer()
            .call_tool(CallToolRequestParams::new(tool.to_string()).with_arguments(arguments))
            .await
            .map_err(|e| ToolError::new(ErrorCode::Failed, format!("The server gave no result: {e}{}", last_lines(&self.log))))
    }
}

fn last_lines(log: &Mutex<VecDeque<String>>) -> String {
    let log = log.lock().unwrap_or_else(|e| e.into_inner());
    if log.is_empty() { String::new() } else { format!("\nIts last output:\n{}", log.iter().cloned().collect::<Vec<_>>().join("\n")) }
}

fn known(server: &str, tool: rmcp::model::Tool) -> KnownTool {
    KnownTool {
        server: server.into(),
        name: tool.name.to_string(),
        description: tool.description.as_deref().unwrap_or_default().to_string(),
        schema: serde_json::Value::Object((*tool.input_schema).clone()),
        read_only: tool.annotations.as_ref().and_then(|a| a.read_only_hint).unwrap_or(false),
    }
}

/// Fill in `${NAME}`, `${NAME:-default}`, `${CLAUDE_PLUGIN_ROOT}` and `${folder:NAME}`.
/// Names that have no value are added to `missing`.
pub fn expand(text: &str, base: &std::path::Path, config: &Config, missing: &mut Vec<String>) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        let Some(length) = rest[start..].find('}') else { break };
        out.push_str(&rest[..start]);
        let inside = &rest[start + 2..start + length];
        rest = &rest[start + length + 1..];
        let (name, default) = inside.split_once(":-").map_or((inside, None), |(name, default)| (name, Some(default)));
        let value = if name == "CLAUDE_PLUGIN_ROOT" || name == "extensionPath" {
            Some(base.to_string_lossy().into_owned())
        } else if let Some(folder) = name.strip_prefix("folder:") {
            config.root(folder).map(|root| root.path.to_string_lossy().into_owned())
        } else {
            std::env::var(name).ok().filter(|v| !v.is_empty())
        };
        match value.or(default.map(String::from)) {
            Some(value) => out.push_str(&value),
            None => missing.push(name.to_string()),
        }
    }
    out.push_str(rest);
    out
}
