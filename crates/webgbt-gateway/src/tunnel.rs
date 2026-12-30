//! Keeps OpenAI's `tunnel-client` running, so that ChatGPT reaches the MCP port
//! over a connection that starts on this computer. No port is opened.

use std::collections::VecDeque;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use process_wrap::tokio::{CommandWrap, KillOnDrop};
use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncRead, BufReader};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;
use webgbt_core::config::{self, Tunnel, create_private_dir, write_private};
use webgbt_core::{Config, Engine, Paths, display, redact, sha256_hex};

use crate::remote;

/// The connection that calls through the tunnel are counted under.
const CONNECTION: &str = "chatgpt";
const VERSION: &str = "0.0.23";
const PROGRAM: &str = if cfg!(windows) { "tunnel-client-runtime.exe" } else { "tunnel-client-runtime" };
const LOG_LINES: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Off,
    Downloading,
    Starting,
    Connected,
    /// OpenAI does not accept the key or the tunnel.
    Refused,
    /// Something else is wrong. It is tried again.
    Failed,
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct View {
    pub state: State,
    pub id: Option<String>,
    pub detail: String,
}

pub struct TunnelControl {
    engine: Engine,
    paths: Paths,
    view: Mutex<(State, String)>,
    wake: Notify,
}

impl TunnelControl {
    pub fn new(engine: Engine, paths: Paths) -> Self {
        Self { engine, paths, view: Mutex::new((State::Off, String::new())), wake: Notify::new() }
    }

    pub fn view(&self) -> View {
        let (state, detail) = self.view.lock().unwrap_or_else(|e| e.into_inner()).clone();
        View { state, id: self.engine.config().tunnel.as_ref().map(|t| t.id.clone()), detail }
    }

    fn set(&self, state: State, detail: &str) {
        let detail = redact::redact(&display::visible(detail)).0.into_owned();
        let mut view = self.view.lock().unwrap_or_else(|e| e.into_inner());
        if *view != (state, detail.clone()) {
            *view = (state, detail);
            drop(view);
            self.engine.touch();
        }
    }

    /// Save the tunnel and connect. An empty key keeps the one saved before.
    pub fn connect(&self, id: &str, key: &str) -> Result<(), String> {
        let (id, key) = (id.trim(), key.trim());
        config::valid_tunnel_id(id)?;
        if key.is_empty() {
            if !self.paths.tunnel_key().exists() {
                return Err("The OpenAI key is missing.".into());
            }
        } else if !key.starts_with("sk-") || key.len() > 512 || !key.chars().all(|c| c.is_ascii_graphic()) {
            return Err("This is not an OpenAI key. It starts with sk-".into());
        } else {
            write_private(&self.paths.tunnel_key(), key.as_bytes()).map_err(|e| format!("Cannot save the key: {e}"))?;
        }
        let mut config = Config::load(&self.paths.config())?;
        if self.saved_connection_key(&config).is_none() {
            config.issue_key(&self.paths, CONNECTION)?;
        }
        let program = config.tunnel.take().and_then(|t| t.program);
        config.tunnel = Some(Tunnel { id: id.into(), program });
        config.save(&self.paths.config())?;
        self.wake.notify_one();
        Ok(())
    }

    /// Stop and forget the OpenAI key.
    pub fn disconnect(&self) -> Result<(), String> {
        let mut config = Config::load(&self.paths.config())?;
        config.tunnel = None;
        config.save(&self.paths.config())?;
        let _ = std::fs::remove_file(self.paths.tunnel_key());
        self.wake.notify_one();
        Ok(())
    }

    fn saved_connection_key(&self, config: &Config) -> Option<String> {
        let key = std::fs::read_to_string(self.paths.key(CONNECTION)).ok()?;
        config.authenticate(key.trim()).filter(|c| c.name == CONNECTION)?;
        Some(key.trim().to_string())
    }

    /// Runs until `stop`. Restarts the client when it ends, more slowly each time.
    pub async fn run(self: Arc<Self>, mcp_port: u16, stop: CancellationToken) {
        let mut pause = Duration::from_secs(2);
        loop {
            let Some(settings) = self.engine.config().tunnel.clone() else {
                self.set(State::Off, "");
                tokio::select! {
                    () = stop.cancelled() => return,
                    () = self.wake.notified() => continue,
                }
            };
            let started = Instant::now();
            // Leaving this block drops the session, which ends the client and all it started.
            let problem = tokio::select! {
                () = stop.cancelled() => return,
                () = self.wake.notified() => { pause = Duration::from_secs(2); continue }
                problem = self.session(&settings, mcp_port) => problem,
            };
            self.set(State::Failed, &problem);
            if started.elapsed() > Duration::from_secs(120) {
                pause = Duration::from_secs(2);
            }
            tokio::select! {
                () = stop.cancelled() => return,
                () = self.wake.notified() => pause = Duration::from_secs(2),
                () = tokio::time::sleep(pause) => pause = (pause * 2).min(Duration::from_secs(60)),
            }
        }
    }

    /// One life of the client. Returns why it ended.
    async fn session(&self, settings: &Tunnel, mcp_port: u16) -> String {
        match self.try_session(settings, mcp_port).await {
            Ok(never) => match never {},
            Err(problem) => problem,
        }
    }

    async fn try_session(&self, settings: &Tunnel, mcp_port: u16) -> Result<std::convert::Infallible, String> {
        let key = std::fs::read_to_string(self.paths.tunnel_key()).map_err(|_| "The OpenAI key is missing.".to_string())?;
        let connection = self.saved_connection_key(&self.engine.config()).ok_or("The key for ChatGPT is missing. Connect again.")?;
        let program = match &settings.program {
            Some(program) => program.clone(),
            None => self.program().await?,
        };
        self.set(State::Starting, "");
        let url_file = self.paths.state().join("tunnel-health-url");
        create_private_dir(&self.paths.state()).map_err(|e| e.to_string())?;
        let _ = std::fs::remove_file(&url_file);

        let mut command = CommandWrap::with_new(&program, |command| {
            command
                .arg("run")
                .args(["--control-plane.tunnel-id", &settings.id])
                .args(["--control-plane.api-key", "env:CONTROL_PLANE_API_KEY"]);
            // The first answer shows whether OpenAI accepts the key, so do not wait long for it.
            command.args(["--control-plane.initial-poll-timeout", "2s"]);
            command.args(["--mcp.server-url", &format!("http://127.0.0.1:{mcp_port}/mcp")]);
            // Secrets go through the environment: command lines can be read by other users.
            command.args(["--mcp.extra-headers", "X-WebGBT-Key: env:WEBGBT_CONNECTION_KEY", "--mcp.oauth-discovery", "disabled"]);
            command.args(["--health.listen-addr", "127.0.0.1:0", "--health.url-file"]).arg(&url_file);
            command.env_clear().envs(environment()).env("CONTROL_PLANE_API_KEY", key.trim()).env("WEBGBT_CONNECTION_KEY", &connection);
            command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
        });
        wrap(&mut command);
        let mut child = command.spawn().map_err(|e| format!("tunnel-client could not be started: {e}"))?;
        let log = Arc::new(Mutex::new(VecDeque::new()));
        if let Some(out) = child.stdout().take() {
            keep_last_lines(out, log.clone());
        }
        if let Some(out) = child.stderr().take() {
            keep_last_lines(out, log.clone());
        }
        let started = Instant::now();
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let config = self.engine.config();
            if config.tunnel.as_ref() != Some(settings) || self.saved_connection_key(&config).as_deref() != Some(&connection) {
                return Err("The settings changed.".into());
            }
            if let Ok(Some(status)) = child.try_wait() {
                tokio::time::sleep(Duration::from_millis(200)).await;
                let lines: Vec<String> = log.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect();
                return Err(format!("tunnel-client stopped ({status}).\n{}", lines.join("\n")));
            }
            match health(&url_file).await {
                Some(health) => {
                    let (state, detail) = judge(&health);
                    // A start that is still under way is no problem yet.
                    if state != State::Failed || started.elapsed() > Duration::from_secs(30) {
                        self.set(state, &detail);
                    }
                }
                None if started.elapsed() > Duration::from_secs(60) => return Err("tunnel-client does not answer.".into()),
                None => {}
            }
        }
    }

    /// The pinned client if it was downloaded before, then one the user installed, then a download.
    async fn program(&self) -> Result<PathBuf, String> {
        let pinned = self.paths.programs().join(format!("tunnel-client-{VERSION}")).join(PROGRAM);
        if pinned.is_file() {
            return Ok(pinned);
        }
        if let Ok(installed) = which::which_global("tunnel-client") {
            return Ok(installed);
        }
        if cfg!(target_os = "macos") {
            // OpenAI does not notarize the archives and asks Mac users not to get around that.
            return Err("Install OpenAI's client first: brew install openai/tools/tunnel-client".into());
        }
        self.set(State::Downloading, "");
        let (url, hash, name) = release()?;
        let folder = self.paths.programs();
        create_private_dir(&folder).map_err(|e| e.to_string())?;
        let archive = folder.join(format!("download-{}.zip", webgbt_core::random_hex(6)));
        let result = download(&url, &archive).await;
        let unpacked = result.and_then(|()| unpack(&archive, hash, name, &pinned));
        let _ = std::fs::remove_file(&archive);
        unpacked.map(|()| pinned)
    }
}

/// SHA-256 of OpenAI's release archives, taken from the SHA256SUMS.txt of the release.
fn release() -> Result<(String, &'static str, &'static str), String> {
    let (target, hash) = match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => ("windows-amd64", "8e3ec48552c29c9c5fe030c6217afbbf0c92550821ff56b06e1aa89157e983ad"),
        ("windows", "aarch64") => ("windows-arm64", "1450571909ff50bba41d99d0039a580d97ff4d0d54732337226455daaa307469"),
        ("linux", "x86_64") => ("linux-amd64", "0283587a666e73943e6c1ecfc650e8b63eafa57aa1bd5a87aa6623d531bc8cbd"),
        ("linux", "aarch64") => ("linux-arm64", "ce2dd7b6b1a33ec09fdd6ea44879ed86ed1ff7170dc24f3b3ac7f31134e84fff"),
        (os, arch) => return Err(format!("OpenAI has no tunnel-client for {os} {arch}.")),
    };
    let url = format!("https://github.com/openai/tunnel-client/releases/download/v{VERSION}/tunnel-client-runtime-v{VERSION}-{target}.zip");
    Ok((url, hash, PROGRAM))
}

/// The system's own curl: it already knows the proxy and the certificates of this computer.
async fn download(url: &str, to: &Path) -> Result<(), String> {
    let curl = match std::env::var_os("SystemRoot") {
        Some(windows) if cfg!(windows) => Path::new(&windows).join("System32").join("curl.exe"),
        _ => PathBuf::from("curl"),
    };
    let mut command = CommandWrap::with_new(curl, |command| {
        command.args(["--fail", "--silent", "--show-error", "--location", "--proto", "=https", "--proto-redir", "=https"]);
        command.args(["--connect-timeout", "20", "--max-time", "900", "--retry", "2", "--output"]).arg(to).arg(url);
        command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
    });
    wrap(&mut command);
    let child = command.spawn().map_err(|e| format!("curl could not be started: {e}"))?;
    let output = Box::into_pin(child.wait_with_output()).await.map_err(|e| e.to_string())?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!("tunnel-client could not be downloaded: {}", String::from_utf8_lossy(&output.stderr).trim()))
}

fn unpack(archive: &Path, hash: &str, name: &str, to: &Path) -> Result<(), String> {
    let data = std::fs::read(archive).map_err(|e| e.to_string())?;
    if sha256_hex(&data) != hash {
        return Err("The downloaded tunnel-client is not the file that OpenAI published. It was deleted.".into());
    }
    let broken = |e: zip::result::ZipError| format!("The downloaded archive cannot be read: {e}");
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(data)).map_err(broken)?;
    let mut program = Vec::new();
    archive.by_name(name).map_err(broken)?.read_to_end(&mut program).map_err(|e| e.to_string())?;
    write_private(to, &program).map_err(|e| e.to_string())?;
    #[cfg(unix)]
    std::fs::set_permissions(to, std::os::unix::fs::PermissionsExt::from_mode(0o700)).map_err(|e| e.to_string())?;
    Ok(())
}

fn wrap(command: &mut CommandWrap) {
    command.wrap(KillOnDrop);
    #[cfg(unix)]
    command.wrap(process_wrap::tokio::ProcessGroup::leader());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.wrap(process_wrap::tokio::CreationFlags(CREATE_NO_WINDOW));
        command.wrap(process_wrap::tokio::JobObject);
    }
}

/// Only what the client needs. It also reads settings from the environment, and
/// those of another tool must not redirect it.
fn environment() -> Vec<(std::ffi::OsString, std::ffi::OsString)> {
    const KEEP: &[&str] = &[
        "PATH",
        "PATHEXT",
        "HOME",
        "USERPROFILE",
        "LOCALAPPDATA",
        "APPDATA",
        "SYSTEMROOT",
        "WINDIR",
        "COMSPEC",
        "TEMP",
        "TMP",
        "TMPDIR",
        "HTTPS_PROXY",
        "HTTP_PROXY",
        "NO_PROXY",
        "SSL_CERT_FILE",
        "SSL_CERT_DIR",
    ];
    std::env::vars_os().filter(|(name, _)| KEEP.contains(&name.to_string_lossy().to_uppercase().as_str())).collect()
}

fn keep_last_lines(out: impl AsyncRead + Unpin + Send + 'static, log: Arc<Mutex<VecDeque<String>>>) {
    tokio::spawn(async move {
        let mut lines = BufReader::new(out).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let mut log = log.lock().unwrap_or_else(|e| e.into_inner());
            log.push_back(display::shorten(&line, 300));
            if log.len() > LOG_LINES {
                log.pop_front();
            }
        }
    });
}

async fn health(url_file: &Path) -> Option<Value> {
    let url = std::fs::read_to_string(url_file).ok()?;
    let port = url.trim().strip_prefix("http://127.0.0.1:")?.split('/').next()?.parse().ok()?;
    let get = remote::get_json(port, "/health?details=true");
    tokio::time::timeout(Duration::from_secs(5), get).await.ok()?.ok()
}

/// Read the client's own report. The field names come from its documentation (schema 1).
fn judge(health: &Value) -> (State, String) {
    let cloud = &health["components"]["control-plane"];
    let mcp = &health["components"]["mcp"];
    let text = |value: &Value| value.as_str().unwrap_or("unknown").to_string();
    match (cloud["status"].as_str(), cloud["details"]["http_status"].as_u64()) {
        (Some("degraded"), Some(code @ (401 | 403 | 404))) => (State::Refused, code.to_string()),
        (Some("degraded"), _) => (State::Failed, format!("OpenAI cannot be reached ({}).", text(&cloud["reason_code"]))),
        (Some("ok"), _) if health["ready"] == true => (State::Connected, String::new()),
        (Some("ok"), _) => (State::Failed, format!("tunnel-client is not ready ({}, {}).", text(&mcp["state"]), text(&mcp["reason_code"]))),
        _ => (State::Starting, String::new()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn report(ready: bool, status: &str, http: u64) -> Value {
        json!({ "ready": ready, "components": {
            "control-plane": { "status": status, "state": "polling", "reason_code": "http_error", "details": { "http_status": http } },
            "mcp": { "status": "unknown", "state": "startup_failed" } } })
    }

    #[test]
    fn the_clients_report_is_understood() {
        assert_eq!(judge(&report(true, "ok", 200)).0, State::Connected);
        assert_eq!(judge(&report(true, "unknown", 0)).0, State::Starting);
        assert_eq!(judge(&report(true, "degraded", 401)), (State::Refused, "401".into()));
        assert_eq!(judge(&report(true, "degraded", 503)).0, State::Failed);
        assert_eq!(judge(&report(false, "ok", 200)).0, State::Failed);
        assert_eq!(judge(&json!({})).0, State::Starting);
    }

    /// Needs the internet. Downloads and checks OpenAI's real file, but does not run it.
    #[cfg(not(target_os = "macos"))]
    #[tokio::test]
    #[ignore = "downloads 10 MB"]
    async fn the_pinned_release_can_be_fetched() {
        let dir = tempfile::tempdir().unwrap();
        let (archive, program) = (dir.path().join("a.zip"), dir.path().join("client"));
        let (url, hash, name) = release().unwrap();
        download(&url, &archive).await.unwrap();
        unpack(&archive, hash, name, &program).unwrap();
        assert!(std::fs::metadata(&program).unwrap().len() > 10_000_000);
    }

    #[test]
    fn a_changed_download_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let archive = dir.path().join("a.zip");
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        zip.start_file("client", zip::write::SimpleFileOptions::default()).unwrap();
        std::io::Write::write_all(&mut zip, b"program").unwrap();
        zip.finish().unwrap();
        let to = dir.path().join("programs/client");
        assert!(unpack(&archive, &"0".repeat(64), "client", &to).is_err());
        assert!(!to.exists());
        let hash = sha256_hex(&std::fs::read(&archive).unwrap());
        unpack(&archive, &hash, "client", &to).unwrap();
        assert_eq!(std::fs::read(&to).unwrap(), b"program");
    }
}
