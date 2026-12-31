//! Fetches a repository with the user's git. Nothing in it is run.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use webgbt_core::config::Root;
use webgbt_core::tool::Context;
use webgbt_protocol::{ErrorCode, ToolError};
use webgbt_tools::command::{CommandPlan, execute};

const MAX_BYTES: u64 = 500 * 1024 * 1024;

/// Where an extension comes from.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    pub url: String,
    pub branch: Option<String>,
    /// A part of the repository, with forward slashes. Empty for all of it.
    pub folder: String,
}

impl Source {
    /// Accepts `owner/repo` for GitHub, an https address, and GitHub's `/tree/<branch>/<folder>` pages.
    pub fn parse(text: &str, folder: Option<&str>) -> Result<Self, ToolError> {
        let invalid = |why: &str| ToolError::new(ErrorCode::InvalidArguments, why.to_string());
        let text = text.trim().trim_end_matches('/');
        let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '/' | '~' | '+');
        let rest = match text.strip_prefix("https://") {
            Some(rest) => rest.to_string(),
            None if text.split('/').count() == 2 && !text.contains(':') => format!("github.com/{text}"),
            None => return Err(invalid("Give an https address of a git repository, or owner/repo for GitHub.")),
        };
        // This also leaves out names, passwords, ports and parameters in the address.
        let parts: Vec<&str> = rest.split('/').collect();
        if parts.len() < 2
            || !rest.chars().all(plain)
            || parts.iter().any(|p| p.is_empty() || *p == ".." || *p == "." || p.starts_with('-'))
        {
            return Err(invalid("This address has a form that is not accepted. Use a plain one like https://github.com/owner/repo"));
        }
        let mut source = match parts.as_slice() {
            ["github.com", owner, repo, "tree", branch, inner @ ..] => {
                Self { url: format!("https://github.com/{owner}/{repo}"), branch: Some(branch.to_string()), folder: inner.join("/") }
            }
            _ => Self { url: format!("https://{rest}"), branch: None, folder: String::new() },
        };
        if let Some(folder) = folder.map(|f| f.trim().trim_start_matches("./").trim_matches('/')).filter(|f| !f.is_empty()) {
            if !folder.split('/').all(|p| !p.is_empty() && p != ".." && p != "." && p != ".git" && !p.contains(['\\', ':', '\0'])) {
                return Err(invalid("folder must be a plain path inside the repository."));
            }
            source.folder = folder.to_string();
        }
        Ok(source)
    }

    pub fn default_name(&self) -> String {
        let last = if self.folder.is_empty() { &self.url } else { &self.folder };
        crate::inspect::slug(last.rsplit('/').next().unwrap_or_default().trim_end_matches(".git"))
    }
}

/// Clone into `to`, which must not exist yet. Returns the commit.
pub async fn clone(source: &Source, to: &Path, context: &Context, schemes: &str) -> Result<String, ToolError> {
    let parent = to.parent().unwrap_or(to).to_path_buf();
    let mut args: Vec<String> = [
        "-c",
        "core.hooksPath=",
        // A link in a repository could point at any file of the user.
        "-c",
        "core.symlinks=false",
        "-c",
        "core.fsmonitor=false",
        "-c",
        "core.longpaths=true",
        "-c",
        "credential.helper=",
        "clone",
        "--quiet",
        "--depth",
        "1",
        "--single-branch",
        "--no-tags",
        "--no-recurse-submodules",
        "--template=",
    ]
    .map(String::from)
    .into();
    if let Some(branch) = &source.branch {
        args.extend(["--branch".into(), branch.clone()]);
    }
    args.extend(["--".into(), source.url.clone(), to.to_string_lossy().into_owned()]);
    let done = git(args, &parent, context, schemes).await?;
    if !done.ok {
        remove(to);
        return Err(ToolError::new(
            ErrorCode::Failed,
            format!("The repository could not be fetched. Private ones are not supported.\n{}", done.text),
        ));
    }
    if size(to) > MAX_BYTES {
        remove(to);
        return Err(ToolError::new(ErrorCode::TooLarge, "The repository is larger than 500 MB, so it was deleted again."));
    }
    let head = git(vec!["rev-parse".into(), "HEAD".into()], to, context, schemes).await?;
    let commit = head.text.lines().find(|l| l.len() >= 40 && l.chars().all(|c| c.is_ascii_hexdigit())).unwrap_or("unknown");
    Ok(commit.to_string())
}

async fn git(args: Vec<String>, cwd: &Path, context: &Context, schemes: &str) -> Result<webgbt_core::tool::Output, ToolError> {
    let root = Root { name: "extensions".into(), path: cwd.into(), write: false, commands: true };
    let mut plan = CommandPlan::new("git", args, cwd, &root, Duration::from_secs(300), &proxies(&context.config.limits.env_pass)).map_err(
        |e| match e.code {
            ErrorCode::NotFound => ToolError::new(
                ErrorCode::NotFound,
                "git is needed for this, but it is not installed. The user can get it from https://git-scm.com",
            ),
            _ => e,
        },
    )?;
    plan.env.extend(
        [
            ("GIT_TERMINAL_PROMPT", "0"),
            ("GCM_INTERACTIVE", "never"),
            ("GIT_ASKPASS", ""),
            ("GIT_ALLOW_PROTOCOL", schemes),
            ("GIT_LFS_SKIP_SMUDGE", "1"),
        ]
        .map(|(name, value)| (OsString::from(name), OsString::from(value))),
    );
    execute(&plan, context.clone()).await
}

/// Networks behind a proxy need these; ordinary commands do not get them.
fn proxies(more: &[String]) -> Vec<String> {
    ["HTTPS_PROXY", "HTTP_PROXY", "NO_PROXY", "ALL_PROXY"].iter().map(|s| s.to_string()).chain(more.iter().cloned()).collect()
}

fn size(folder: &Path) -> u64 {
    let mut total = 0;
    let mut open: Vec<PathBuf> = vec![folder.into()];
    while let Some(next) = open.pop() {
        for entry in std::fs::read_dir(next).into_iter().flatten().flatten() {
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => open.push(entry.path()),
                Ok(_) => total += entry.metadata().map(|m| m.len()).unwrap_or(0),
                Err(_) => {}
            }
        }
    }
    total
}

pub fn remove(folder: &Path) {
    let _ = std::fs::remove_dir_all(folder);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_https_addresses_are_accepted() {
        let parse = |text: &str| Source::parse(text, None);
        assert_eq!(parse("owner/repo").unwrap().url, "https://github.com/owner/repo");
        assert_eq!(parse("https://gitlab.com/a/b/c.git").unwrap().url, "https://gitlab.com/a/b/c.git");
        let part = parse("https://github.com/o/r/tree/main/skills/pdf").unwrap();
        assert_eq!(
            (part.url.as_str(), part.branch.as_deref(), part.folder.as_str()),
            ("https://github.com/o/r", Some("main"), "skills/pdf")
        );
        assert_eq!(part.default_name(), "pdf");
        for bad in [
            "file:///etc",
            "ext::sh -c x",
            "git@github.com:o/r",
            "ssh://h/r",
            "http://h/r",
            "-u/x",
            "https://user:pw@h/r",
            "https://h/r?x=1",
            "https://h/../r",
            "https://h",
            "https://h/--upload-pack=x",
            "https://h/a b",
            "C:/x",
            "../x",
            "",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_folder_stays_inside() {
        assert_eq!(Source::parse("o/r", Some("./a/b/")).unwrap().folder, "a/b");
        for bad in ["../x", "a/../b", "/a/./b", "C:\\x", ".git"] {
            assert!(Source::parse("o/r", Some(bad)).is_err(), "{bad}");
        }
    }
}
