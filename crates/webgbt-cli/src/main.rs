mod antigravity;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use serde::Deserialize;
use webgbt_core::config::{Root, check_root, valid_name};
use webgbt_core::{Config, Paths, audit};
use webgbt_gateway::remote::{Remote, run_stdio};

#[derive(Parser)]
#[command(name = "webgbt", version, about = "Let a web AI chat work with folders you open, with your approval.")]
struct Cli {
    /// Without one, WebGBT starts
    #[command(subcommand)]
    command: Option<Command>,
}

#[derive(Subcommand)]
enum Command {
    /// Open a folder and start: the quickest way to begin
    Open {
        path: PathBuf,
        /// Allow edits, each one approved by you
        #[arg(long)]
        write: bool,
        /// Allow commands, each one approved by you
        #[arg(long)]
        commands: bool,
        #[arg(long)]
        no_browser: bool,
    },
    /// Start with the folders opened before
    Serve {
        /// Open every folder and never ask, until you switch it off
        #[arg(long)]
        full_access: bool,
        #[arg(long)]
        no_browser: bool,
    },
    /// Open every folder on this computer and never ask, or stop doing so
    FullAccess { state: Switch },
    /// Add, remove or show opened folders
    #[command(subcommand)]
    Folder(Folder),
    /// Create a key for a chat and show how to connect it
    Connect {
        /// chatgpt, claude, mistral, or another name from `webgbt providers`
        provider: String,
        /// Replace an existing key
        #[arg(long)]
        renew: bool,
    },
    /// Take a chat's key away
    Disconnect { name: String },
    /// Skills, plugins and MCP servers that a chat may install with your approval
    #[command(subcommand)]
    Extensions(Extensions),
    /// Allow or remove the host name of a tunnel
    #[command(subcommand)]
    Host(Host),
    /// Show what each chat supports
    Providers,
    /// Look for problems
    Doctor,
    /// Check that the log was not changed
    VerifyLog,
    /// Speak MCP on standard input and output, for a tunnel or a local client
    #[command(hide = true)]
    Stdio {
        #[arg(long)]
        connection: String,
    },
}

#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
enum Switch {
    On,
    Off,
}

#[derive(Subcommand)]
enum Folder {
    /// Open a folder, or change what is allowed in it
    Add {
        name: String,
        path: PathBuf,
        #[arg(long)]
        write: bool,
        #[arg(long)]
        commands: bool,
    },
    Remove {
        name: String,
    },
    List,
}

#[derive(Subcommand)]
enum Extensions {
    /// Let chats ask to install and use extensions
    On,
    Off,
    List,
    Remove {
        name: String,
    },
}

#[derive(Subcommand)]
enum Host {
    Add { name: String },
    Remove { name: String },
}

#[derive(Deserialize)]
struct Provider {
    id: String,
    name: String,
    mcp: Mcp,
    relay: Relay,
    connect: Vec<String>,
}

#[derive(Deserialize)]
struct Relay {
    status: String,
}

#[derive(Deserialize)]
struct Mcp {
    status: String,
    plans: BTreeMap<String, String>,
    limits: Vec<String>,
    webgbt: String,
}

fn providers() -> Vec<Provider> {
    macro_rules! load {
        ($($name:literal),*) => { vec![$(serde_json::from_str(include_str!(concat!("../../../providers/", $name, ".json"))).expect($name)),*] };
    }
    load!("chatgpt", "claude", "gemini", "antigravity", "grok", "mistral", "perplexity", "deepseek", "generic")
}

fn paths() -> Result<Paths, String> {
    if let Some(home) = std::env::var_os("WEBGBT_HOME") {
        return Ok(Paths::new(home.into()));
    }
    let dirs = directories::ProjectDirs::from("", "", "webgbt").ok_or("Your home folder was not found. Set WEBGBT_HOME.")?;
    Ok(Paths::new(dirs.data_local_dir().to_path_buf()))
}

fn load(paths: &Paths) -> Result<Config, String> {
    if paths.config().exists() { Config::load(&paths.config()) } else { Ok(Config::default()) }
}

fn main() -> ExitCode {
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().expect("a runtime");
    let result = runtime.block_on(run(Cli::parse().command.unwrap_or(Command::Serve { full_access: false, no_browser: false })));
    // Do not wait for a reader blocked on standard input.
    runtime.shutdown_background();
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

async fn run(command: Command) -> Result<(), String> {
    let paths = paths()?;
    match command {
        Command::Open { path, write, commands, no_browser } => {
            let name = add_folder(&paths, None, &path, write, commands)?;
            println!("Opened {name}.");
            serve(&paths, !no_browser).await
        }
        Command::Serve { full_access, no_browser } => {
            if full_access {
                switch_full_access(&paths, true)?;
            }
            serve(&paths, !no_browser).await
        }
        Command::FullAccess { state } => switch_full_access(&paths, state == Switch::On),
        Command::Folder(Folder::Add { name, path, write, commands }) => {
            add_folder(&paths, Some(name), &path, write, commands).map(|name| println!("Opened {name}."))
        }
        Command::Folder(Folder::Remove { name }) => change(&paths, |config| {
            let before = config.roots.len();
            config.roots.retain(|r| !r.name.eq_ignore_ascii_case(&name));
            if config.roots.len() == before { Err(format!("There is no opened folder called {name}.")) } else { Ok(()) }
        }),
        Command::Folder(Folder::List) => {
            for root in load(&paths)?.roots {
                println!("{}  {}  {}", root.name, allowed(&root), root.path.display());
            }
            Ok(())
        }
        Command::Connect { provider, renew } => connect(&paths, &provider, renew),
        Command::Disconnect { name } => {
            let _ = std::fs::remove_file(paths.key(&name));
            if name == "antigravity" {
                antigravity::remove()?;
            }
            change(&paths, |config| {
                config.connections.retain(|c| c.name != name);
                Ok(())
            })
        }
        Command::Extensions(what) => {
            let store = webgbt_extensions::store::Store::new(&paths.state());
            match what {
                Extensions::On => {
                    change(&paths, |config| {
                        config.extensions = true;
                        Ok(())
                    })?;
                    println!("On. Chats see the new tools after they refresh their tool list.");
                    println!("Each download and each program still asks you first. Programs of others run with your own rights.");
                    Ok(())
                }
                Extensions::Off => change(&paths, |config| {
                    config.extensions = false;
                    Ok(())
                }),
                Extensions::List => {
                    for e in store.list() {
                        let state = if e.enabled { "enabled" } else { "not enabled" };
                        println!("{}  {state}  {} tools, {} skills  {} {}", e.name, e.tools.len(), e.skills.len(), e.source, e.commit);
                    }
                    Ok(())
                }
                Extensions::Remove { name } => store.remove(&name),
            }
        }
        Command::Host(Host::Add { name }) => {
            let name = name.trim_start_matches("https://").trim_end_matches('/').to_lowercase();
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-')) {
                return Err("Give only the host name, like example.trycloudflare.com".into());
            }
            change(&paths, |config| {
                if !config.server.public_hosts.contains(&name) {
                    config.server.public_hosts.push(name.clone());
                }
                Ok(())
            })
        }
        Command::Host(Host::Remove { name }) => change(&paths, |config| {
            config.server.public_hosts.retain(|h| !h.eq_ignore_ascii_case(&name));
            Ok(())
        }),
        Command::Providers => {
            for p in providers() {
                println!(
                    "{} ({})\n  official MCP: {}\n  WebGBT over MCP: {}\n  copy and paste: {}",
                    p.name, p.id, p.mcp.status, p.mcp.webgbt, p.relay.status
                );
                for (plan, what) in &p.mcp.plans {
                    println!("  {plan}: {what}");
                }
                for limit in &p.mcp.limits {
                    println!("  limit: {limit}");
                }
            }
            Ok(())
        }
        Command::Doctor => doctor(&paths).await,
        Command::VerifyLog => {
            let verified = audit::verify(&paths.audit())?;
            println!("{} entries, unchanged.", verified.entries);
            Ok(())
        }
        Command::Stdio { connection } => {
            valid_name(&connection)?;
            let key = std::fs::read_to_string(paths.key(&connection))
                .map_err(|_| format!("There is no key for '{connection}'. Run `webgbt connect {connection}` first."))?;
            run_stdio(Remote { port: load(&paths)?.server.mcp_port, key: key.trim().to_string() }).await
        }
    }
}

fn allowed(root: &Root) -> &'static str {
    match (root.write, root.commands) {
        (false, false) => "read only",
        (true, false) => "read, edit",
        (false, true) => "read, commands",
        (true, true) => "read, edit, commands",
    }
}

fn change(paths: &Paths, edit: impl FnOnce(&mut Config) -> Result<(), String>) -> Result<(), String> {
    let mut config = load(paths)?;
    edit(&mut config)?;
    config.save(&paths.config())
}

fn switch_full_access(paths: &Paths, on: bool) -> Result<(), String> {
    webgbt_core::config::create_private_dir(&paths.home).map_err(|e| e.to_string())?;
    change(paths, |config| {
        config.full_access = on;
        Ok(())
    })?;
    if on {
        println!("Full access is on: every folder is open and nothing asks, until `webgbt full-access off`.");
        println!(
            "Text that the chat reads, such as a web page, could then make it run a command. Use this only on your own computer, and share the connection with nobody."
        );
    } else {
        println!("Full access is off. Only the folders you opened can be used, and requests ask first.");
    }
    Ok(())
}

fn add_folder(paths: &Paths, name: Option<String>, path: &std::path::Path, write: bool, commands: bool) -> Result<String, String> {
    webgbt_core::config::create_private_dir(&paths.home).map_err(|e| e.to_string())?;
    let home = directories::BaseDirs::new().map(|d| d.home_dir().to_path_buf());
    let real = check_root(path, home.as_deref(), &paths.home)?;
    let mut config = load(paths)?;
    let known = config.roots.iter().find(|r| r.path == real).map(|r| r.name.clone());
    let name = name.or(known).unwrap_or_else(|| name_for(&real, &config));
    let root = Root { name: name.clone(), path: real, write, commands };
    match config.roots.iter_mut().find(|r| r.name.eq_ignore_ascii_case(&name)) {
        Some(existing) => *existing = root,
        None => config.roots.push(root),
    }
    config.save(&paths.config())?;
    Ok(name)
}

/// A short name from the folder's own, without replacing another folder.
fn name_for(path: &std::path::Path, config: &Config) -> String {
    let own = path.file_name().unwrap_or_default().to_string_lossy();
    let base: String = own.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '-' }).take(30).collect();
    let base = base.trim_matches('-');
    let base = if base.is_empty() { "folder" } else { base };
    let mut name = base.to_string();
    let mut number = 2;
    while config.root(&name).is_some() {
        name = format!("{base}-{number}");
        number += 1;
    }
    name
}

fn connect(paths: &Paths, id: &str, renew: bool) -> Result<(), String> {
    let id = id.to_lowercase();
    let provider = providers().into_iter().find(|p| p.id == id).ok_or("Unknown chat. See `webgbt providers`.")?;
    if provider.connect.is_empty() {
        return Err(format!("{}: {}. Until then use copy and paste, which works with every chat.", provider.name, provider.mcp.webgbt));
    }
    let mut config = load(paths)?;
    let known = config.connections.iter().any(|c| c.name == id);
    if !known || renew {
        let key = config.issue_key(paths, &id)?;
        config.save(&paths.config())?;
        if !matches!(id.as_str(), "chatgpt" | "antigravity") {
            println!("Key (treat it like a password): {key}\n");
        }
    } else {
        println!("{} already has a key. Use --renew for a new one.\n", provider.name);
    }
    let program = std::env::current_exe().map_err(|e| e.to_string())?;
    // tunnel-client splits this like a shell does; forward slashes also work on Windows.
    let program = program.to_string_lossy().replace('\\', "/");
    let program = if program.contains(' ') { format!("'{program}'") } else { program };
    let bridge = format!("{program} stdio --connection {id}");
    let url = format!("http://127.0.0.1:{}/mcp", config.server.mcp_port);
    if id == "antigravity" {
        antigravity::add(&std::env::current_exe().map_err(|e| e.to_string())?)?;
    }
    println!("To connect {}:", provider.name);
    for (index, step) in provider.connect.iter().enumerate() {
        println!("{}. {}", index + 1, step.replace("{bridge}", &bridge).replace("{mcp_url}", &url));
    }
    Ok(())
}

async fn serve(paths: &Paths, browser: bool) -> Result<(), String> {
    if !paths.config().exists() {
        Config::default().save(&paths.config())?;
    }
    let running = webgbt_gateway::serve::start(paths).await?;
    let link = running.console_link();
    println!("WebGBT is running. Approve requests here:\n\n  {link}\n");
    println!("The link works once. Press Enter for a new one, Ctrl+C to stop.");
    println!("MCP address for connections: http://{}/mcp", running.mcp_address);
    if running.engine.config().full_access {
        println!("Full access is ON: every folder is open and nothing asks. `webgbt full-access off` ends it.");
    }
    if browser {
        open_browser(&link);
    }
    // Reading the keyboard blocks, so it gets its own thread.
    let (send, mut lines) = tokio::sync::mpsc::unbounded_channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lines() {
            if line.is_err() || send.send(()).is_err() {
                break;
            }
        }
    });
    let stop = tokio::signal::ctrl_c();
    tokio::pin!(stop);
    loop {
        tokio::select! {
            _ = &mut stop => break,
            Some(()) = lines.recv() => {
                let link = running.console_link();
                println!("  {link}");
                if browser {
                    open_browser(&link);
                }
            }
        }
    }
    println!("Stopping.");
    running.stop().await;
    Ok(())
}

fn open_browser(link: &str) {
    let mut command = if cfg!(windows) {
        let mut command = std::process::Command::new("rundll32");
        command.arg("url.dll,FileProtocolHandler");
        command
    } else {
        std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" })
    };
    let quiet = std::process::Stdio::null;
    if command.arg(link).stdin(quiet()).stdout(quiet()).stderr(quiet()).spawn().is_err() {
        println!("Your browser could not be opened. Open the link above yourself.");
    }
}

async fn doctor(paths: &Paths) -> Result<(), String> {
    println!("Settings: {}", paths.home.display());
    let config = load(paths)?;
    if config.full_access {
        println!("- full access: ON. Every folder is open and nothing asks.");
    } else if config.roots.is_empty() {
        println!("- No folder is opened. Run `webgbt open <folder>`.");
    }
    for root in &config.roots {
        let state = if root.path.is_dir() { "ok" } else { "MISSING" };
        println!("- folder {}: {}, {state}", root.name, allowed(root));
    }
    for connection in &config.connections {
        let Ok(key) = std::fs::read_to_string(paths.key(&connection.name)) else {
            println!("- {}: its key file is missing. Run `webgbt connect {} --renew`.", connection.name, connection.name);
            continue;
        };
        let remote = Remote { port: config.server.mcp_port, key: key.trim().into() };
        match webgbt_gateway::mcp::Backend::tools(&remote, "").await {
            Ok(tools) => println!("- {}: ok, {} tools", connection.name, tools.len()),
            Err(problem) => println!("- {}: {problem}", connection.name),
        }
    }
    match audit::verify(&paths.audit()) {
        Ok(verified) => println!("- log: {} entries, unchanged", verified.entries),
        Err(problem) => println!("- log: {problem}"),
    }
    Ok(())
}
