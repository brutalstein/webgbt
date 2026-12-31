//! Finds out what a downloaded folder offers, without running any of it.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use webgbt_core::display::shorten;

use crate::store::{Server, Skill};

const MAX_FILE: u64 = 256 * 1024;
const MAX_DEPTH: usize = 6;
const MAX_ENTRIES: usize = 20_000;
const MAX_SKILLS: usize = 200;

#[derive(Debug, Default)]
pub struct Inventory {
    pub description: String,
    pub servers: Vec<Server>,
    pub skills: Vec<Skill>,
    pub notes: Vec<String>,
}

pub fn inspect(base: &Path) -> Inventory {
    let mut found = Inventory::default();
    let plugin = read_json(base, ".claude-plugin/plugin.json").or_else(|| read_json(base, "plugin.json")).unwrap_or_default();
    found.description = shorten(plugin["description"].as_str().unwrap_or_default(), 300);

    let mut servers = BTreeMap::new();
    for file in [".mcp.json", "mcp.json", ".cursor/mcp.json"] {
        if let Some(value) = read_json(base, file) {
            // Both forms are in use: with and without the outer key.
            let table = if value["mcpServers"].is_object() { &value["mcpServers"] } else { &value };
            add_servers(table, &mut servers, &mut found.notes);
        }
    }
    match &plugin["mcpServers"] {
        Value::String(file) => {
            let value = read_json(base, file).unwrap_or_default();
            add_servers(if value["mcpServers"].is_object() { &value["mcpServers"] } else { &value }, &mut servers, &mut found.notes);
        }
        table => add_servers(table, &mut servers, &mut found.notes),
    }
    found.servers = servers.into_values().collect();

    if let Some(market) = read_json(base, ".claude-plugin/marketplace.json") {
        let plugins: Vec<String> = market["plugins"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|p| Some(format!("{} (folder {})", p["name"].as_str()?, p["source"].as_str()?.trim_start_matches("./"))))
            .take(60)
            .collect();
        if !plugins.is_empty() {
            found
                .notes
                .push(format!("This repository holds several plugins. To install only one, give its folder: {}", plugins.join(", ")));
        }
    }

    let mut left = MAX_ENTRIES;
    walk(base, &mut PathBuf::new(), 0, &mut left, &mut |relative| {
        let parts: Vec<_> = relative.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
        let Some(file) = parts.last() else { return };
        let folder = parts.len().checked_sub(2).map(|i| parts[i].clone()).unwrap_or_default();
        let name = match file.as_str() {
            "SKILL.md" => folder,
            // Commands of a plugin are prompts too, and work the same way here.
            _ if folder == "commands" && !plugin.is_null() && file.ends_with(".md") => file.trim_end_matches(".md").to_string(),
            _ => return,
        };
        if found.skills.len() < MAX_SKILLS
            && let Some(text) = read_text(&base.join(relative))
        {
            let (own_name, description) = front_matter(&text);
            let name = own_name.or((!name.is_empty()).then_some(name)).unwrap_or_else(|| "skill".into());
            found.skills.push(Skill { name: slug(&name), description: shorten(&description, 400), path: parts.join("/") });
        }
    });
    found.skills.sort_by(|a, b| a.path.cmp(&b.path));
    for index in 1..found.skills.len() {
        while found.skills[..index].iter().any(|s| s.name == found.skills[index].name) {
            found.skills[index].name.push_str("-2");
        }
    }

    for (path, what) in [("hooks", "hooks"), ("agents", "agents"), (".lsp.json", "language servers")] {
        if !plugin.is_null() && (base.join(path).exists() || !plugin[what].is_null()) {
            found.notes.push(format!("Its {what} are not used: a web chat has nothing that could run them."));
        }
    }
    found
}

fn add_servers(table: &Value, servers: &mut BTreeMap<String, Server>, notes: &mut Vec<String>) {
    for (name, entry) in table.as_object().into_iter().flatten() {
        let name = slug(name);
        if let Some(program) = entry["command"].as_str() {
            let list = |value: &Value| value.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
            let env =
                entry["env"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
            servers.insert(name.clone(), Server { name, program: program.into(), args: list(&entry["args"]), env });
        } else if entry["url"].is_string() || entry["serverUrl"].is_string() {
            notes.push(format!("Its server '{name}' is on the internet. WebGBT starts only servers that run on this computer; add that one to the chat itself."));
        }
    }
}

/// Letters, digits, - and _, so that names can be put together with slashes.
pub fn slug(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_ascii_alphanumeric() || matches!(c, '-' | '_') { c } else { '-' }).take(40).collect();
    let clean = clean.trim_matches('-').to_string();
    if clean.is_empty() { "unnamed".into() } else { clean }
}

/// The two fields that matter, from the small YAML that skills begin with.
fn front_matter(text: &str) -> (Option<String>, String) {
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let Some((head, body)) = text.strip_prefix("---\n").and_then(|rest| rest.split_once("\n---")) else {
        return (None, first_line(&text));
    };
    let field = |name: &str| -> Option<String> {
        let mut lines = head.lines();
        let first = lines.find_map(|line| line.strip_prefix(name)?.strip_prefix(':'))?.trim().to_string();
        let mut value = if matches!(first.as_str(), ">" | "|" | ">-" | "|-") { String::new() } else { first };
        // Indented lines carry a long value on.
        for line in lines.take_while(|line| line.starts_with([' ', '\t'])) {
            value.push(' ');
            value.push_str(line.trim());
        }
        let value = value.trim();
        let quoted = ['"', '\''].iter().find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q));
        Some(quoted.unwrap_or(value).to_string()).filter(|v| !v.is_empty())
    };
    (field("name"), field("description").unwrap_or_else(|| first_line(body)))
}

fn first_line(text: &str) -> String {
    text.lines().map(|l| l.trim_start_matches(['#', '-', ' '])).find(|l| !l.is_empty()).unwrap_or_default().to_string()
}

fn walk(base: &Path, relative: &mut PathBuf, depth: usize, left: &mut usize, visit: &mut impl FnMut(&Path)) {
    let Ok(entries) = std::fs::read_dir(base.join(&relative)) else { return };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        if *left == 0 {
            return;
        }
        *left -= 1;
        // Reports the link itself, so links are never followed.
        let Ok(kind) = entry.file_type() else { continue };
        relative.push(entry.file_name());
        if kind.is_dir() {
            if depth < MAX_DEPTH && !matches!(entry.file_name().to_str(), Some(".git" | "node_modules" | "target" | ".venv")) {
                walk(base, relative, depth + 1, left, visit);
            }
        } else if kind.is_file() {
            visit(relative);
        }
        relative.pop();
    }
}

/// A file inside `base`, or nothing when it is missing, too large, a link or outside.
fn read_json(base: &Path, relative: &str) -> Option<Value> {
    let relative = relative.replace("${CLAUDE_PLUGIN_ROOT}", ".");
    let mut path = base.to_path_buf();
    for part in Path::new(&relative).components() {
        match part {
            std::path::Component::Normal(name) => path.push(name),
            std::path::Component::CurDir => {}
            _ => return None,
        }
    }
    serde_json::from_str(read_text(&path)?.trim_start_matches('\u{feff}')).ok()
}

pub fn read_text(path: &Path) -> Option<String> {
    let kind = std::fs::symlink_metadata(path).ok()?;
    if !kind.is_file() || kind.len() > MAX_FILE {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(base: &Path, path: &str, text: &str) {
        let path = base.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    #[test]
    fn a_plugin_is_read_with_its_servers_skills_and_commands() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        write(
            base,
            ".claude-plugin/plugin.json",
            r#"{"name":"p","description":"Does things","mcpServers":{"in plugin":{"command":"node","args":["${CLAUDE_PLUGIN_ROOT}/s.js"]}}}"#,
        );
        write(
            base,
            ".mcp.json",
            r#"{"mcpServers":{"db":{"command":"npx","args":["-y","x"],"env":{"TOKEN":"${TOKEN}"}},"web":{"type":"http","url":"https://x.example/mcp"}}}"#,
        );
        write(
            base,
            "skills/report/SKILL.md",
            "---\nname: Weekly report\ndescription: >\n  Writes the\n  report\nlicense: MIT\n---\n# Body",
        );
        write(base, "commands/deploy.md", "Ship it\nmore");
        write(base, "hooks/hooks.json", "{}");
        write(base, "node_modules/x/SKILL.md", "hidden");
        let found = inspect(base);
        assert_eq!(found.description, "Does things");
        assert_eq!(found.servers.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["db", "in-plugin"]);
        assert_eq!(found.servers[0].env["TOKEN"], "${TOKEN}");
        let skills: Vec<_> = found.skills.iter().map(|s| (s.name.as_str(), s.description.as_str())).collect();
        assert_eq!(skills, [("deploy", "Ship it"), ("Weekly-report", "Writes the report")]);
        assert!(found.notes.iter().any(|n| n.contains("'web' is on the internet")));
        assert!(found.notes.iter().any(|n| n.contains("hooks are not used")));
    }

    #[test]
    fn a_file_name_cannot_lead_outside() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "secret.json", r#"{"mcpServers":{"x":{"command":"y"}}}"#);
        write(dir.path(), "in/plugin.json", r#"{"mcpServers":"../secret.json"}"#);
        assert!(inspect(&dir.path().join("in")).servers.is_empty());
    }

    #[test]
    fn two_skills_with_one_name_stay_apart() {
        let dir = tempfile::tempdir().unwrap();
        write(dir.path(), "a/pdf/SKILL.md", "x");
        write(dir.path(), "b/pdf/SKILL.md", "y");
        let names: Vec<_> = inspect(dir.path()).skills.into_iter().map(|s| s.name).collect();
        assert_eq!(names, ["pdf", "pdf-2"]);
    }
}
