//! The stdio bridge: a small process that an MCP client or a tunnel starts,
//! forwarding to the WebGBT that is already running.

use http_body_util::{BodyExt, Full, Limited};
use hyper::body::Bytes;
use hyper_util::rt::TokioIo;
use rmcp::ServiceExt;
use serde::de::DeserializeOwned;
use tokio::net::TcpStream;
use webgbt_protocol::{Reply, ToolCall, ToolSpec};

use crate::mcp::{Backend, McpServer};

const MAX_REPLY: usize = 8 * 1024 * 1024;

#[derive(Clone)]
pub struct Remote {
    pub port: u16,
    pub key: String,
}

impl Remote {
    /// One connection for each request: closing it is how a cancelled call reaches the engine.
    pub async fn post<T: DeserializeOwned>(&self, path: &str, body: Vec<u8>) -> Result<T, String> {
        let stream = TcpStream::connect(("127.0.0.1", self.port))
            .await
            .map_err(|_| "WebGBT is not running on this computer. Ask the user to start it with `webgbt serve`.".to_string())?;
        let broken = |e: hyper::Error| format!("The connection to WebGBT broke: {e}");
        let (mut sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream)).await.map_err(broken)?;
        // Aborted on drop, which closes the socket.
        let _driver = AbortOnDrop(tokio::spawn(connection));
        let request = hyper::Request::post(path)
            .header("host", format!("127.0.0.1:{}", self.port))
            .header("content-type", "application/json")
            .header("authorization", format!("Bearer {}", self.key))
            .body(Full::new(Bytes::from(body)))
            .map_err(|e| e.to_string())?;
        let response = sender.send_request(request).await.map_err(broken)?;
        let status = response.status();
        let bytes = Limited::new(response.into_body(), MAX_REPLY).collect().await.map_err(|e| e.to_string())?.to_bytes();
        if !status.is_success() {
            return Err(format!("WebGBT answered {status}. Run `webgbt doctor` for details."));
        }
        serde_json::from_slice(&bytes).map_err(|e| format!("WebGBT gave an unexpected answer: {e}"))
    }
}

struct AbortOnDrop<T>(tokio::task::JoinHandle<T>);

impl<T> Drop for AbortOnDrop<T> {
    fn drop(&mut self) {
        self.0.abort();
    }
}

impl Backend for Remote {
    async fn tools(&self, _: &str) -> Result<Vec<ToolSpec>, String> {
        self.post("/bridge/tools", Vec::new()).await
    }
    async fn call(&self, _: &str, call: ToolCall) -> Result<Reply, String> {
        self.post("/bridge/call", serde_json::to_vec(&call).map_err(|e| e.to_string())?).await
    }
}

/// Serve MCP on standard input and output until the client closes them.
pub async fn run_stdio(remote: Remote) -> Result<(), String> {
    let service = McpServer { backend: remote }.serve(rmcp::transport::stdio()).await.map_err(|e| e.to_string())?;
    service.waiting().await.map_err(|e| e.to_string())?;
    Ok(())
}
