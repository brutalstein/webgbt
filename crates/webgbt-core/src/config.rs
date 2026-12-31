//! User configuration. Default deny: an empty file gives access to nothing.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const DEFAULT_CONSOLE_PORT: u16 = 7420;
pub const DEFAULT_MCP_PORT: u16 = 7421;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    /// Whether a chat may ask to install skills, plugins and MCP servers.
    #[serde(default)]
    pub extensions: bool,
    /// Every drive open for everything, and nothing asks. For one person's own computer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub full_access: bool,
    /// Look for requests on the clipboard and put their results there.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub clipboard: bool,
    #[serde(default)]
    pub server: Server,
    #[serde(default)]
    pub limits: Limits,
    /// OpenAI's Secure MCP Tunnel, which connects ChatGPT without opening a port.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tunnel: Option<Tunnel>,
    #[serde(default)]
    pub roots: Vec<Root>,
    #[serde(default)]
    pub connections: Vec<Connection>,
    /// WebGBT's own folder, which its file tools never open. Set when the settings are applied.
    #[serde(skip)]
    pub private: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Server {
    pub console_port: u16,
    pub mcp_port: u16,
    /// Host names a tunnel may use for the MCP port. Loopback is always allowed.
    pub public_hosts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Limits {
    /// How long a call may hold its connection before it becomes an operation id.
    pub inline_wait_seconds: u64,
    pub approval_seconds: u64,
    pub command_seconds: u64,
    pub max_command_seconds: u64,
    /// Largest text returned to a model in one reply.
    pub reply_bytes: usize,
    pub concurrent_calls: usize,
    pub concurrent_commands: usize,
    pub concurrent_agents: usize,
    /// Extra environment variables that commands may see, by name.
    pub env_pass: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Tunnel {
    pub id: String,
    /// Use this tunnel-client instead of the one WebGBT downloads.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<PathBuf>,
}

/// A folder the user opened.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Root {
    pub name: String,
    pub path: PathBuf,
    #[serde(default)]
    pub write: bool,
    #[serde(default)]
    pub commands: bool,
}

/// A client allowed to call tools. Only the hash of its key is kept here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Connection {
    pub name: String,
    pub provider: String,
    pub key_sha256: String,
}

impl Default for Server {
    fn default() -> Self {
        Self { console_port: DEFAULT_CONSOLE_PORT, mcp_port: DEFAULT_MCP_PORT, public_hosts: Vec::new() }
    }
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            // ChatGPT's web client was seen to give up and repeat calls after 60 s.
            inline_wait_seconds: 40,
            approval_seconds: 600,
            // Nobody waits on the connection for this long, so a build may take its time.
            command_seconds: 600,
            max_command_seconds: 6 * 3600,
            reply_bytes: 24 * 1024,
            concurrent_calls: 8,
            concurrent_commands: 8,
            concurrent_agents: 4,
            env_pass: Vec::new(),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            extensions: false,
            full_access: false,
            clipboard: false,
            server: Server::default(),
            limits: Limits::default(),
            tunnel: None,
            roots: Vec::new(),
            connections: Vec::new(),
            private: None,
        }
    }
}

impl Config {
    /// The settings as they apply to calls. Only for use, never for saving:
    /// with full access it holds every drive as an opened folder.
    pub fn applied(mut self, home: Option<&Path>) -> Self {
        self.private = home.map(|home| dunce::canonicalize(home).unwrap_or_else(|_| home.into()));
        if self.full_access {
            self.extensions = true;
            for root in &mut self.roots {
                (root.write, root.commands) = (true, true);
            }
            self.roots.extend(drives());
        }
        self
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
        let config: Config = toml::from_str(&text).map_err(|e| format!("{} is not valid: {e}", path.display()))?;
        config.validate()?;
        Ok(config)
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        self.validate()?;
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_private(path, text.as_bytes()).map_err(|e| format!("Cannot write {}: {e}", path.display()))
    }

    fn validate(&self) -> Result<(), String> {
        if self.version != 1 {
            return Err(format!("Unsupported configuration version {}", self.version));
        }
        if self.server.console_port == self.server.mcp_port && self.server.mcp_port != 0 {
            return Err("console_port and mcp_port must differ: only the MCP port may be tunnelled".into());
        }
        if let Some(tunnel) = &self.tunnel {
            valid_tunnel_id(&tunnel.id)?;
        }
        for (index, root) in self.roots.iter().enumerate() {
            valid_name(&root.name)?;
            if self.roots[..index].iter().any(|other| other.name.eq_ignore_ascii_case(&root.name)) {
                return Err(format!("Two folders are called '{}'", root.name));
            }
        }
        for (index, connection) in self.connections.iter().enumerate() {
            valid_name(&connection.name)?;
            if self.connections[..index].iter().any(|other| other.name == connection.name) {
                return Err(format!("Two connections are called '{}'", connection.name));
            }
        }
        Ok(())
    }

    pub fn root(&self, name: &str) -> Option<&Root> {
        self.roots.iter().find(|root| root.name.eq_ignore_ascii_case(name))
    }

    /// The connection a key belongs to. Every entry is compared.
    pub fn authenticate(&self, key: &str) -> Option<&Connection> {
        let hash = crate::sha256_hex(key.as_bytes());
        let mut found = None;
        for connection in &self.connections {
            if crate::constant_time_eq(&connection.key_sha256, &hash) {
                found = Some(connection);
            }
        }
        found
    }
}

impl Config {
    /// Give a chat a new key. The key goes to a private file and only its hash into the settings.
    pub fn issue_key(&mut self, paths: &Paths, name: &str) -> Result<String, String> {
        let key = format!("wgbt_{}", crate::random_hex(32));
        write_private(&paths.key(name), key.as_bytes()).map_err(|e| format!("Cannot save the key: {e}"))?;
        self.connections.retain(|c| c.name != name);
        self.connections.push(Connection { name: name.into(), provider: name.into(), key_sha256: crate::sha256_hex(key.as_bytes()) });
        Ok(key)
    }
}

/// Drives as folders. Their names make shown paths ordinary ones: `C:` + `/Users`,
/// and nothing + `/home`. No user can give a folder such a name.
fn drives() -> Vec<Root> {
    let drive = |name: String, path: PathBuf| Root { name, path, write: true, commands: true };
    if cfg!(windows) {
        ('A'..='Z').map(|letter| drive(format!("{letter}:"), format!("{letter}:\\").into())).collect()
    } else {
        vec![drive(String::new(), "/".into())]
    }
}

/// `tunnel_<32>` or `tunnel_<namespace of 4>_<32>`, as OpenAI documents it.
pub fn valid_tunnel_id(id: &str) -> Result<(), String> {
    let plain = |part: &str, length: usize| part.len() == length && part.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit());
    let ok = id.strip_prefix("tunnel_").is_some_and(|rest| match rest.split_once('_') {
        Some((namespace, rest)) => plain(namespace, 4) && plain(rest, 32),
        None => plain(rest, 32),
    });
    if ok { Ok(()) } else { Err("This is not a tunnel ID. It starts with tunnel_ and is followed by 32 letters and digits.".into()) }
}

pub fn valid_name(name: &str) -> Result<(), String> {
    let ok = !name.is_empty() && name.len() <= 40 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
    if ok { Ok(()) } else { Err(format!("'{name}' is not a valid name: use letters, digits, - and _")) }
}

/// Refuse folders that would open far more than intended.
pub fn check_root(path: &Path, home: Option<&Path>, private: &Path) -> Result<PathBuf, String> {
    // Without Windows' \\?\ prefix, which many programs do not accept as a working folder.
    let real = dunce::canonicalize(path).map_err(|e| format!("Cannot open {}: {e}", path.display()))?;
    if !real.is_dir() {
        return Err(format!("{} is not a folder", path.display()));
    }
    if real.parent().is_none() {
        return Err("A whole drive cannot be opened. Choose a project folder.".into());
    }
    if let Some(home) = home.and_then(|h| dunce::canonicalize(h).ok())
        && home.starts_with(&real)
    {
        return Err("Your home folder, or a folder above it, cannot be opened. Choose a project folder.".into());
    }
    if let Ok(private) = dunce::canonicalize(private)
        && (private.starts_with(&real) || real.starts_with(&private))
    {
        return Err("This folder holds WebGBT's own settings and keys, so it cannot be opened.".into());
    }
    Ok(real)
}

/// Where WebGBT keeps its own files.
#[derive(Debug, Clone)]
pub struct Paths {
    pub home: PathBuf,
}

impl Paths {
    pub fn new(home: PathBuf) -> Self {
        Self { home }
    }
    pub fn config(&self) -> PathBuf {
        self.home.join("config.toml")
    }
    pub fn audit(&self) -> PathBuf {
        self.home.join("audit.jsonl")
    }
    /// Plans and the copies that make edits undoable.
    pub fn state(&self) -> PathBuf {
        self.home.join("state")
    }
    /// The OpenAI key that may only use tunnels. Readable by the user only.
    pub fn tunnel_key(&self) -> PathBuf {
        self.home.join("openai-tunnel.key")
    }
    /// Programs that WebGBT downloaded with the user's agreement.
    pub fn programs(&self) -> PathBuf {
        self.home.join("programs")
    }
    /// Raw key of a connection, for the stdio bridge. Readable by the user only.
    pub fn key(&self, connection: &str) -> PathBuf {
        self.home.join("keys").join(connection)
    }
}

/// Create or replace a file that only the current user can read.
pub fn write_private(path: &Path, data: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(parent) = path.parent() {
        create_private_dir(parent)?;
    }
    let temporary = path.with_extension(format!("tmp-{}", crate::random_hex(6)));
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&temporary)?;
    let result = file.write_all(data).and_then(|()| file.sync_all()).and_then(|()| std::fs::rename(&temporary, path));
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary);
    }
    result
}

/// On Windows the profile folder's own access list already limits this to the user.
pub fn create_private_dir(path: &Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unknown_settings_are_refused_rather_than_ignored() {
        assert!(toml::from_str::<Config>("version = 1\n[[roots]]\nname='a'\npath='/x'\nwrit=true").is_err());
    }

    #[test]
    fn dangerous_folders_are_refused() {
        let base = tempfile::tempdir().unwrap();
        let home = base.path().join("home");
        let private = home.join("private");
        let project = home.join("project");
        std::fs::create_dir_all(&private).unwrap();
        std::fs::create_dir_all(&project).unwrap();
        let check = |p: &Path| check_root(p, Some(&home), &private);
        assert!(check(&project).is_ok());
        assert!(check(&home).is_err());
        assert!(check(base.path()).is_err());
        assert!(check(&private).is_err());
        assert!(check(Path::new(if cfg!(windows) { "C:\\" } else { "/" })).is_err());
    }

    #[test]
    fn full_access_opens_every_drive_but_never_reaches_the_settings_file() {
        let folder = Root { name: "demo".into(), path: "/demo".into(), write: false, commands: false };
        let saved = Config { full_access: true, roots: vec![folder], ..Config::default() };
        let applied = saved.clone().applied(None);
        assert!(applied.extensions && applied.roots.len() > 1 && applied.roots.iter().all(|r| r.write && r.commands));
        assert!(applied.save(&std::env::temp_dir().join("never-written.toml")).is_err());
        assert_eq!(Config::default().applied(None).roots, vec![]);
        assert!(!toml::to_string(&Config::default()).unwrap().contains("full_access"));
    }

    #[test]
    fn tunnel_ids_have_a_fixed_form() {
        let tail = "0123456789abcdef0123456789abcdef";
        assert!(valid_tunnel_id(&format!("tunnel_{tail}")).is_ok());
        assert!(valid_tunnel_id(&format!("tunnel_us01_{tail}")).is_ok());
        for bad in [tail.to_string(), "tunnel_".into(), format!("tunnel_{tail}0"), format!("tunnel_{tail} --x"), format!("sk-{tail}")] {
            assert!(valid_tunnel_id(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn keys_are_matched_by_hash() {
        let mut config = Config::default();
        config.connections.push(Connection {
            name: "chatgpt".into(),
            provider: "chatgpt".into(),
            key_sha256: crate::sha256_hex(b"secret"),
        });
        assert_eq!(config.authenticate("secret").unwrap().name, "chatgpt");
        assert!(config.authenticate("Secret").is_none());
        assert!(config.authenticate("").is_none());
    }

    #[cfg(unix)]
    #[test]
    fn private_files_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let base = tempfile::tempdir().unwrap();
        let path = base.path().join("d/key");
        write_private(&path, b"x").unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(std::fs::metadata(path.parent().unwrap()).unwrap().permissions().mode() & 0o777, 0o700);
    }
}
