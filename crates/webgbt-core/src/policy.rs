//! Decides whether a call may run, must be approved, or is refused.

use webgbt_protocol::{ErrorCode, ToolError};

use crate::Config;
use crate::tool::Capability;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Allow,
    Ask,
    Deny(String),
}

/// A person's answer on an approval card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Once,
    /// Also allow the same capability for this connection until WebGBT stops.
    Session,
    /// For a command: allow every command in that folder until WebGBT stops.
    AllCommands,
    Deny,
}

/// Something a person allowed for the rest of the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Grant {
    pub id: String,
    pub connection: String,
    pub capability: Capability,
}

impl Grant {
    pub fn covers(&self, connection: &str, capability: &Capability) -> bool {
        let same = match (&self.capability, capability) {
            (Capability::AnyCommand { root }, Capability::Command { root: asked, .. }) => root == asked,
            (granted, asked) => can_grant(asked) && granted == asked,
        };
        self.connection == connection && same
    }
}

/// Edits can be allowed for a session because each one can be undone. Files that
/// other programs run by themselves are the exception and always ask.
pub fn can_grant(capability: &Capability) -> bool {
    matches!(
        capability,
        Capability::Read { .. }
            | Capability::Write { runs_code: false, .. }
            | Capability::Command { .. }
            | Capability::ExtensionTool { .. }
    )
}

/// `always_ask` is set by lanes where the person's approval is part of the lane.
pub fn evaluate(config: &Config, grants: &[Grant], connection: &str, capability: &Capability, always_ask: bool) -> Verdict {
    if let Some(name) = capability.root() {
        let Some(root) = config.root(name) else {
            return Verdict::Deny(format!("There is no opened folder called '{name}'."));
        };
        match capability {
            Capability::Write { .. } if !root.write => {
                return Verdict::Deny(format!(
                    "The folder '{name}' is read-only. Its owner can change that with `webgbt folder add {name} <path> --write`."
                ));
            }
            Capability::Command { .. } | Capability::AnyCommand { .. } if !root.commands => {
                return Verdict::Deny(format!("Commands are switched off for the folder '{name}'."));
            }
            _ => {}
        }
    }
    let extending = matches!(
        capability,
        Capability::SeeExtensions | Capability::Download { .. } | Capability::EnableExtension { .. } | Capability::ExtensionTool { .. }
    );
    if extending && !config.extensions {
        return Verdict::Deny("Extensions are switched off. The user can allow them with `webgbt extensions on`.".into());
    }
    // Calls inside a batch are judged one by one, so the batch itself is nothing to ask about.
    if config.full_access || matches!(capability, Capability::ListRoots | Capability::SeeExtensions | Capability::Batch) {
        return Verdict::Allow;
    }
    if always_ask {
        return Verdict::Ask;
    }
    let granted = grants.iter().any(|grant| grant.covers(connection, capability));
    if granted { Verdict::Allow } else { Verdict::Ask }
}

impl Verdict {
    pub fn denied(&self) -> Option<ToolError> {
        match self {
            Verdict::Deny(reason) => Some(ToolError::new(ErrorCode::NotPermitted, reason.clone())),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Root;

    fn config(write: bool, commands: bool) -> Config {
        Config { roots: vec![Root { name: "demo".into(), path: "/demo".into(), write, commands }], ..Config::default() }
    }
    fn read() -> Capability {
        Capability::Read { root: "demo".into() }
    }
    fn command(arg: &str) -> Capability {
        Capability::Command { root: "demo".into(), cwd: "demo".into(), argv: vec!["git".into(), arg.into()] }
    }
    fn write(runs_code: bool) -> Capability {
        Capability::Write { root: "demo".into(), runs_code }
    }
    fn grant(connection: &str, capability: Capability) -> Grant {
        Grant { id: "g".into(), connection: connection.into(), capability }
    }

    #[test]
    fn nothing_is_allowed_by_default() {
        let empty = Config::default();
        assert!(matches!(evaluate(&empty, &[], "c", &read(), false), Verdict::Deny(_)));
        assert_eq!(evaluate(&config(false, false), &[], "c", &read(), false), Verdict::Ask);
        assert!(matches!(evaluate(&config(false, true), &[], "c", &write(false), false), Verdict::Deny(_)));
        assert!(matches!(evaluate(&config(true, false), &[], "c", &command("status"), false), Verdict::Deny(_)));
    }

    #[test]
    fn full_access_never_asks_and_knows_only_real_folders() {
        let config = Config { full_access: true, ..config(false, false) }.applied(None);
        for capability in [read(), command("push"), write(true), Capability::Download { source: "x".into() }] {
            assert_eq!(evaluate(&config, &[], "c", &capability, true), Verdict::Allow);
        }
        assert!(matches!(evaluate(&config, &[], "c", &Capability::Read { root: "other".into() }, false), Verdict::Deny(_)));
    }

    #[test]
    fn a_grant_covers_one_connection_and_one_exact_capability() {
        let config = config(true, true);
        let grants = [grant("a", read()), grant("a", command("status"))];
        assert_eq!(evaluate(&config, &grants, "a", &read(), false), Verdict::Allow);
        assert_eq!(evaluate(&config, &grants, "b", &read(), false), Verdict::Ask);
        assert_eq!(evaluate(&config, &grants, "a", &command("status"), false), Verdict::Allow);
        assert_eq!(evaluate(&config, &grants, "a", &command("push"), false), Verdict::Ask);
        assert_eq!(evaluate(&config, &grants, "a", &read(), true), Verdict::Ask);
    }

    #[test]
    fn a_grant_for_all_commands_stays_in_its_folder_and_connection() {
        let mut config = config(false, true);
        config.roots.push(Root { name: "other".into(), path: "/other".into(), write: false, commands: true });
        let grants = [grant("a", Capability::AnyCommand { root: "demo".into() })];
        let elsewhere = Capability::Command { root: "other".into(), cwd: "other".into(), argv: vec!["git".into()] };
        assert_eq!(evaluate(&config, &grants, "a", &command("push"), false), Verdict::Allow);
        assert_eq!(evaluate(&config, &grants, "b", &command("push"), false), Verdict::Ask);
        assert_eq!(evaluate(&config, &grants, "a", &elsewhere, false), Verdict::Ask);
        assert_eq!(evaluate(&config, &grants, "a", &read(), false), Verdict::Ask);
        assert_eq!(evaluate(&config, &grants, "a", &command("push"), true), Verdict::Ask);
    }

    #[test]
    fn a_grant_does_not_outlive_the_permission_of_the_folder() {
        let grants = [grant("a", command("status"))];
        assert!(matches!(evaluate(&config(true, false), &grants, "a", &command("status"), false), Verdict::Deny(_)));
    }

    #[test]
    fn a_grant_for_edits_leaves_out_files_that_run_by_themselves() {
        let grants = [grant("a", write(false)), grant("a", write(true))];
        assert_eq!(evaluate(&config(true, true), &grants, "a", &write(false), false), Verdict::Allow);
        assert_eq!(evaluate(&config(true, true), &grants, "a", &write(true), false), Verdict::Ask);
    }
}
