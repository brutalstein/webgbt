//! What is installed: one folder for each extension, with a record beside its files.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use webgbt_core::config::{create_private_dir, valid_name, write_private};
use webgbt_protocol::{ErrorCode, ToolError};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Extension {
    pub name: String,
    /// Address it was fetched from. Empty when it is only a server command.
    pub source: String,
    pub commit: String,
    /// The part of the repository that is used.
    pub folder: String,
    pub description: String,
    pub installed_ms: u64,
    /// Nothing of an extension is used before a person allowed that.
    pub enabled: bool,
    pub servers: Vec<Server>,
    pub skills: Vec<Skill>,
    pub tools: Vec<KnownTool>,
    /// What was found but is not used, and other remarks.
    pub notes: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Server {
    pub name: String,
    pub program: String,
    #[serde(default)]
    pub args: Vec<String>,
    /// Values may hold `${NAME}`, filled in from WebGBT's own environment at start.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Skill {
    pub name: String,
    pub description: String,
    /// From the extension's folder, with forward slashes.
    pub path: String,
}

/// A tool as its server described it when the person enabled it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct KnownTool {
    pub server: String,
    pub name: String,
    pub description: String,
    pub schema: Value,
    pub read_only: bool,
}

impl KnownTool {
    pub fn fingerprint(&self) -> String {
        webgbt_core::sha256_hex(serde_json::to_string(self).unwrap_or_default().as_bytes())
    }
}

#[derive(Clone)]
pub struct Store {
    base: PathBuf,
}

impl Store {
    pub fn new(state: &Path) -> Self {
        Self { base: state.join("extensions") }
    }

    fn home(&self, name: &str) -> PathBuf {
        self.base.join(name)
    }

    pub fn files(&self, name: &str) -> PathBuf {
        self.home(name).join("files")
    }

    /// The folder of the extension itself, which may be a part of a repository.
    pub fn base(&self, extension: &Extension) -> PathBuf {
        let files = self.files(&extension.name);
        if extension.folder.is_empty() { files } else { files.join(&extension.folder) }
    }

    pub fn load(&self, name: &str) -> Result<Extension, ToolError> {
        let missing = || ToolError::new(ErrorCode::NotFound, format!("No extension is called '{name}'. See find_tools."));
        valid_name(name).map_err(|_| missing())?;
        let text = std::fs::read(self.home(name).join("record.json")).map_err(|_| missing())?;
        serde_json::from_slice(&text).map_err(|e| ToolError::new(ErrorCode::Failed, format!("The record of '{name}' is damaged: {e}")))
    }

    pub fn list(&self) -> Vec<Extension> {
        let Ok(entries) = std::fs::read_dir(&self.base) else { return Vec::new() };
        let mut found: Vec<Extension> = entries.flatten().filter_map(|e| self.load(e.file_name().to_str()?).ok()).collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    }

    pub fn save(&self, extension: &Extension) -> Result<(), ToolError> {
        let failed = |e: String| ToolError::new(ErrorCode::Failed, format!("The extension could not be saved: {e}"));
        valid_name(&extension.name).map_err(failed)?;
        create_private_dir(&self.files(&extension.name)).map_err(|e| failed(e.to_string()))?;
        let text = serde_json::to_vec_pretty(extension).map_err(|e| failed(e.to_string()))?;
        write_private(&self.home(&extension.name).join("record.json"), &text).map_err(|e| failed(e.to_string()))
    }

    pub fn remove(&self, name: &str) -> Result<(), String> {
        valid_name(name)?;
        if !self.home(name).exists() {
            return Err(format!("No extension is called '{name}'."));
        }
        // Without its record it is gone, even when a file is still in use.
        let _ = std::fs::remove_file(self.home(name).join("record.json"));
        std::fs::remove_dir_all(self.home(name))
            .map_err(|e| format!("Some files of '{name}' are still in use ({e}). Stop WebGBT and try again."))
    }
}
