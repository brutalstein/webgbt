//! Add WebGBT to the list of MCP servers that Google documents for Antigravity.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

const NAME: &str = "webgbt";
const SERVERS: &str = "mcpServers";

fn file() -> Result<PathBuf, String> {
    let home = std::env::home_dir().ok_or("Your home folder was not found.")?;
    Ok(home.join(".gemini").join("config").join("mcp_config.json"))
}

fn read(path: &Path) -> Result<Map<String, Value>, String> {
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Map::new()),
        Err(e) => return Err(format!("Cannot read {}: {e}", path.display())),
    };
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    let settings: Map<String, Value> =
        serde_json::from_str(&text).map_err(|e| format!("{} is not valid, so it was left as it is: {e}", path.display()))?;
    if settings.get(SERVERS).is_some_and(|servers| !servers.is_object()) {
        return Err(format!("{} has an unknown shape, so it was left as it is.", path.display()));
    }
    Ok(settings)
}

/// Other servers stay, and the file as it was is kept beside it.
fn write(path: &Path, settings: &Map<String, Value>) -> Result<(), String> {
    let failed = |e: std::io::Error| format!("Cannot write {}: {e}", path.display());
    if path.exists() {
        std::fs::copy(path, path.with_extension("json.before-webgbt")).map_err(failed)?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    webgbt_core::config::write_private(path, format!("{text}\n").as_bytes()).map_err(failed)
}

pub fn add(program: &Path) -> Result<(), String> {
    let path = file()?;
    let mut settings = read(&path)?;
    let entry = json!({ "command": program, "args": ["stdio", "--connection", "antigravity"] });
    let servers = settings.entry(SERVERS).or_insert_with(|| json!({}));
    if servers[NAME] != entry {
        servers[NAME] = entry;
        write(&path, &settings)?;
    }
    println!("Added to {}.\n", path.display());
    Ok(())
}

pub fn remove() -> Result<(), String> {
    let path = file()?;
    let mut settings = read(&path)?;
    let gone = settings.get_mut(SERVERS).and_then(Value::as_object_mut).and_then(|servers| servers.remove(NAME));
    if gone.is_some() { write(&path, &settings) } else { Ok(()) }
}
