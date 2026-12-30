//! Turn `folder/inner/path` from a model into a handle inside an opened folder.

use std::io;
use std::path::{Component, Path, PathBuf};

use cap_std::ambient_authority;
use cap_std::fs::Dir;
use webgbt_core::Config;
use webgbt_core::config::Root;
use webgbt_protocol::{ErrorCode, ToolError};

/// A checked place inside one opened folder. `real` has no links left in it.
#[derive(Debug, Clone)]
pub struct Place {
    pub root: Root,
    /// Path with links resolved, relative to the folder. Empty for the folder itself.
    pub real: PathBuf,
}

impl Place {
    /// The name shown to people and models: always with forward slashes.
    pub fn shown(&self) -> String {
        shown(&self.root.name, &self.real)
    }

    pub fn open_root(&self) -> Result<Dir, ToolError> {
        open_root(&self.root)
    }

    pub fn absolute(&self) -> PathBuf {
        if self.real.as_os_str().is_empty() { self.root.path.clone() } else { self.root.path.join(&self.real) }
    }
}

pub fn shown(root: &str, relative: &Path) -> String {
    let mut name = root.to_string();
    for part in relative.components() {
        name.push('/');
        name.push_str(&part.as_os_str().to_string_lossy());
    }
    name
}

pub fn open_root(root: &Root) -> Result<Dir, ToolError> {
    Dir::open_ambient_dir(&root.path, ambient_authority())
        .map_err(|e| ToolError::new(ErrorCode::NotFound, format!("The opened folder '{}' cannot be reached: {}", root.name, e.kind())))
}

fn split<'a>(config: &'a Config, path: &str) -> Result<(&'a Root, PathBuf), ToolError> {
    let outside = || {
        let names: Vec<&str> = config.roots.iter().map(|r| r.name.as_str()).collect();
        let names = if names.is_empty() { "none".into() } else { names.join(", ") };
        ToolError::new(ErrorCode::OutsideRoot, format!("Paths must start with an opened folder ({names}) and stay inside it."))
    };
    let path = path.replace('\\', "/");
    let mut parts = path.split('/').filter(|part| !part.is_empty() && *part != ".");
    if path.starts_with('/') {
        return Err(outside());
    }
    let root = parts.next().and_then(|name| config.root(name)).ok_or_else(outside)?;
    let mut relative = PathBuf::new();
    for part in parts {
        if part == ".." || part.contains('\0') || !matches!(Path::new(part).components().next(), Some(Component::Normal(_))) {
            return Err(outside());
        }
        if cfg!(windows) && !plain_on_windows(part) {
            return Err(ToolError::new(
                ErrorCode::InvalidArguments,
                "This name has a special meaning on Windows. Use the plain long name.",
            ));
        }
        relative.push(part);
    }
    Ok((root, relative))
}

/// Names that Windows would read as something else: streams (`a:b`), short
/// names (`SECRET~1`), trailing dots or spaces, and devices.
fn plain_on_windows(part: &str) -> bool {
    let stem = part.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|n| n.chars().count() == 1 && n.chars().all(|c| c.is_ascii_digit() || "¹²³".contains(c)))
    };
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || numbered("COM") || numbered("LPT");
    let short = part.char_indices().any(|(i, c)| c == '~' && part[i + 1..].starts_with(|c: char| c.is_ascii_digit()));
    !device && !short && !part.contains([':', '*', '?', '"', '<', '>', '|']) && !part.ends_with(['.', ' '])
}

/// An existing file or folder.
pub fn existing(config: &Config, path: &str) -> Result<Place, ToolError> {
    let (root, relative) = split(config, path)?;
    if relative.as_os_str().is_empty() {
        return Ok(Place { root: root.clone(), real: relative });
    }
    refuse_sensitive(root, &relative)?;
    let real = open_root(root)?.canonicalize(&relative).map_err(|e| explain(&e, root, &relative))?;
    // A harmless name may be a link to a sensitive one.
    refuse_sensitive(root, &real)?;
    Ok(Place { root: root.clone(), real })
}

/// A file that does not exist yet, in a folder that does.
pub fn new_file(config: &Config, path: &str) -> Result<Place, ToolError> {
    let (root, relative) = split(config, path)?;
    refuse_sensitive(root, &relative)?;
    let invalid = || ToolError::new(ErrorCode::InvalidArguments, "A file name is missing.");
    let name = relative.file_name().ok_or_else(invalid)?;
    let parent = relative.parent().unwrap_or(Path::new(""));
    let parent = if parent.as_os_str().is_empty() {
        PathBuf::new()
    } else {
        open_root(root)?.canonicalize(parent).map_err(|e| explain(&e, root, parent))?
    };
    let real = parent.join(name);
    refuse_sensitive(root, &real)?;
    Ok(Place { root: root.clone(), real })
}

pub fn explain(error: &io::Error, root: &Root, relative: &Path) -> ToolError {
    let name = shown(&root.name, relative);
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::NotADirectory => ToolError::new(ErrorCode::NotFound, format!("{name} does not exist.")),
        // cap-std reports a path that leads out of the folder this way.
        io::ErrorKind::PermissionDenied => ToolError::new(
            ErrorCode::OutsideRoot,
            format!("{name} cannot be opened: it leads outside the folder, or the system refuses it."),
        ),
        kind => ToolError::new(ErrorCode::Failed, format!("{name}: {kind}")),
    }
}

fn refuse_sensitive(root: &Root, relative: &Path) -> Result<(), ToolError> {
    if is_sensitive(relative) {
        return Err(ToolError::new(
            ErrorCode::SensitivePath,
            format!("{} usually holds secrets, so WebGBT never opens it.", shown(&root.name, relative)),
        ));
    }
    Ok(())
}

/// Files and folders whose usual purpose is to hold credentials.
pub fn is_sensitive(relative: &Path) -> bool {
    relative.components().any(|part| {
        let name = part.as_os_str().to_string_lossy().to_lowercase();
        let name = name.as_str();
        let folder = matches!(name, ".ssh" | ".gnupg" | ".aws" | ".azure" | ".kube" | ".docker" | ".password-store" | "gcloud" | ".webgbt");
        let env = (name == ".env" || name.starts_with(".env.") || name.ends_with(".env"))
            && !matches!(name, ".env.example" | ".env.sample" | ".env.template" | ".env.dist");
        let file = matches!(
            name,
            ".netrc"
                | "_netrc"
                | ".npmrc"
                | ".pypirc"
                | ".pgpass"
                | ".git-credentials"
                | ".htpasswd"
                | ".vault-token"
                | ".dockercfg"
                | "credentials"
                | "credentials.json"
                | "credentials.toml"
                | "secrets.json"
                | "secrets.yaml"
                | "secrets.yml"
                | "secrets.toml"
                | "service-account.json"
                | "login data"
                | "cookies"
                | "cookies.sqlite"
                | "logins.json"
                | "key4.db"
                | "wallet.dat"
        );
        let key = [".pem", ".key", ".p12", ".pfx", ".jks", ".keystore", ".kdbx", ".ppk", ".ovpn", ".tfstate", ".tfvars"]
            .iter()
            .any(|ending| name.ends_with(ending));
        let ssh = ["id_rsa", "id_dsa", "id_ecdsa", "id_ed25519"]
            .iter()
            .any(|k| name == *k || name.starts_with(&format!("{k}.")) && !name.ends_with(".pub"));
        folder || env || file || key || ssh
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_special_names_are_recognised() {
        for bad in ["a.txt:stream", "SECRET~1", "ENV~1.TXT", "nul", "NUL.txt", "com1", "lpt9.log", "a.", "a ", "CON .txt", "a?b"] {
            assert!(!plain_on_windows(bad), "{bad}");
        }
        for good in ["a.txt", "~lock", "console.rs", "com10", "file~", "nullable.ts", "ölçüm.md"] {
            assert!(plain_on_windows(good), "{good}");
        }
    }

    #[test]
    fn secrets_are_known_by_name_in_any_case_and_depth() {
        for bad in [
            ".env",
            "a/.ENV",
            ".env.production",
            "prod.env",
            "keys/server.PEM",
            ".ssh/config",
            "id_ed25519",
            "id_rsa.bak",
            "x/.aws/credentials",
            "terraform.tfstate",
        ] {
            assert!(is_sensitive(Path::new(bad)), "{bad}");
        }
        for good in ["src/env.rs", ".env.example", "environment.md", "id_rsa.pub", "keyboard.ts", "docs/credentials.md", "monkey.txt"] {
            assert!(!is_sensitive(Path::new(good)), "{good}");
        }
    }
}
