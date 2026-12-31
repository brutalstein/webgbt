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
    // The top of a drive, which has no name of its own.
    if name.is_empty() || name.ends_with(':') {
        name.push('/');
    }
    name
}

pub fn open_root(root: &Root) -> Result<Dir, ToolError> {
    Dir::open_ambient_dir(&root.path, ambient_authority())
        .map_err(|e| ToolError::new(ErrorCode::NotFound, format!("The opened folder '{}' cannot be reached: {}", root.name, e.kind())))
}

/// A path may start with the name of an opened folder, or be an ordinary full
/// path that leads into one. With full access every drive is an opened folder.
fn split<'a>(config: &'a Config, path: &str) -> Result<(&'a Root, PathBuf), ToolError> {
    let outside = || {
        if config.full_access {
            return ToolError::new(ErrorCode::OutsideRoot, format!("Give a full path, like {}, without '..'.", example()));
        }
        let names: Vec<&str> = config.roots.iter().map(|r| r.name.as_str()).collect();
        let names = if names.is_empty() { "none".into() } else { names.join(", ") };
        ToolError::new(ErrorCode::OutsideRoot, format!("Paths must start with an opened folder ({names}) and stay inside it."))
    };
    let mut path = path.replace('\\', "/");
    if let Some(rest) = path.strip_prefix("//?/") {
        path = rest.into();
    }
    if (path == "~" || path.starts_with("~/"))
        && config.full_access
        && let Some(home) = std::env::home_dir()
    {
        path = format!("{}{}", home.to_string_lossy().replace('\\', "/"), &path[1..]);
    }
    let mut parts = path.split('/').filter(|part| !part.is_empty() && *part != ".");
    let drive = path.as_bytes().get(1) == Some(&b':') && cfg!(windows);
    let full = path.starts_with('/') && cfg!(unix) || drive;
    if path.starts_with('/') && !full {
        return Err(outside());
    }
    let mut start = PathBuf::from("/");
    let mut root = None;
    if drive {
        let name = parts.next().unwrap_or_default();
        if name.len() != 2 || !name.as_bytes()[0].is_ascii_alphabetic() {
            return Err(outside());
        }
        start = PathBuf::from(format!("{name}\\"));
    } else if !full {
        root = Some(parts.next().filter(|name| !name.is_empty()).and_then(|name| config.root(name)).ok_or_else(outside)?);
    }
    let mut relative = PathBuf::new();
    for part in parts {
        if part == ".." || part.contains('\0') || !matches!(Path::new(part).components().next(), Some(Component::Normal(_))) {
            return Err(outside());
        }
        // Windows itself hands out short names, as in `C:/Users/SOMEON~1/AppData/Local/Temp`. With
        // full access links are followed to the real name first, and that name is checked.
        let short = config.full_access && plain_on_windows(&part.replace('~', "-"));
        if cfg!(windows) && !short && !plain_on_windows(part) {
            return Err(ToolError::new(
                ErrorCode::InvalidArguments,
                "This name has a special meaning on Windows. Use the plain long name.",
            ));
        }
        relative.push(part);
    }
    match root {
        Some(root) => Ok((root, relative)),
        None => inside(config, &start.join(relative)).ok_or_else(outside),
    }
}

fn example() -> &'static str {
    if cfg!(windows) { "C:/Users/name/project" } else { "/home/name/project" }
}

/// The innermost opened folder that holds a full path.
fn inside<'a>(config: &'a Config, full: &Path) -> Option<(&'a Root, PathBuf)> {
    let same = |a: Component, b: Component| a == b || cfg!(windows) && a.as_os_str().eq_ignore_ascii_case(b.as_os_str());
    let below = |root: &Root| {
        let mut parts = full.components();
        root.path.components().all(|own| parts.next().is_some_and(|part| same(own, part))).then(|| parts.as_path().to_path_buf())
    };
    config.roots.iter().filter_map(|root| Some((root, below(root)?))).min_by_key(|(_, relative)| relative.components().count())
}

/// Follow links. With one drive or folder as the border, `cap-std` does it and
/// refuses links that lead out. With full access links may lead anywhere.
fn follow(config: &Config, root: &Root, relative: &Path) -> Result<Place, ToolError> {
    if !config.full_access {
        let real = open_root(root)?.canonicalize(relative).map_err(|e| explain(&e, root, relative))?;
        return Ok(Place { root: root.clone(), real });
    }
    let full = dunce::canonicalize(root.path.join(relative)).map_err(|e| explain(&e, root, relative))?;
    // A network drive resolves to a name that is no drive. Its own path works as it is.
    let (root, real) = inside(config, &full).unwrap_or((root, relative.to_path_buf()));
    Ok(Place { root: root.clone(), real })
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
    let place = follow(config, root, &relative)?;
    // A harmless name may be a link to a sensitive one.
    refuse_sensitive(&place.root, &place.real)?;
    refuse_private(config, &place)?;
    Ok(place)
}

/// A file that does not exist yet. Folders on the way to it may be missing too.
pub fn new_file(config: &Config, path: &str) -> Result<Place, ToolError> {
    let (root, relative) = split(config, path)?;
    refuse_sensitive(root, &relative)?;
    if relative.file_name().is_none() {
        return Err(ToolError::new(ErrorCode::InvalidArguments, "A file name is missing."));
    }
    let mut parent = relative.parent().unwrap_or(Path::new(""));
    let mut place = loop {
        if parent.as_os_str().is_empty() {
            break Place { root: root.clone(), real: PathBuf::new() };
        }
        match follow(config, root, parent) {
            Ok(place) => break place,
            Err(error) if error.code == ErrorCode::NotFound => parent = parent.parent().unwrap_or(Path::new("")),
            Err(error) => return Err(error),
        }
    };
    let missing = relative.strip_prefix(parent).unwrap_or(&relative).to_path_buf();
    // A link that leads nowhere also counts as missing, and must not be followed later.
    let first = missing.components().next().map(|c| place.real.join(c)).unwrap_or_default();
    if missing.components().count() > 1 && place.open_root()?.symlink_metadata(&first).is_ok() {
        return Err(ToolError::new(ErrorCode::NotFound, format!("{} is not a folder.", shown(&place.root.name, &first))));
    }
    place.real.push(missing);
    refuse_sensitive(&place.root, &place.real)?;
    refuse_private(config, &place)?;
    Ok(place)
}

/// Keys, settings and the log are nobody's working files.
fn refuse_private(config: &Config, place: &Place) -> Result<(), ToolError> {
    let full = place.absolute();
    match &config.private {
        Some(private) if full.starts_with(private) => Err(ToolError::new(
            ErrorCode::SensitivePath,
            format!("{} holds WebGBT's own settings and keys, so its file tools never open it.", place.shown()),
        )),
        _ => Ok(()),
    }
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
    fn a_full_path_belongs_to_the_innermost_folder() {
        let root = |name: &str, path: &str| Root { name: name.into(), path: path.into(), write: false, commands: false };
        let base = if cfg!(windows) { "C:\\" } else { "/" };
        let config = Config { roots: vec![root("a", &format!("{base}a")), root("b", &format!("{base}a/b"))], ..Config::default() };
        let find = |path: &str| split(&config, path).map(|(root, rest)| (root.name.clone(), shown("", &rest)));
        assert_eq!(find(&format!("{base}a/b/c")).unwrap(), ("b".into(), "/c".into()));
        assert_eq!(find(&format!("{base}a/bc")).unwrap(), ("a".into(), "/bc".into()));
        assert_eq!(find("b/c").unwrap(), ("b".into(), "/c".into()));
        for bad in [format!("{base}ab"), base.into(), format!("{base}a/../etc"), "c/x".into(), "".into(), "~/x".into()] {
            assert_eq!(find(&bad).unwrap_err().code, ErrorCode::OutsideRoot, "{bad}");
        }
        assert_eq!(split(&config, r"C:\a\b").is_ok(), cfg!(windows));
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
