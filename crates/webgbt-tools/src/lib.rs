//! Built-in tools: files, search, edits and commands.

pub mod agent;
pub mod command;
pub mod edit;
mod outline;
mod overview;
pub mod paths;
pub mod plan;
mod read;
mod search;

use webgbt_core::registry::Registry;

/// Every built-in tool. This is the only place that lists them.
pub fn registry() -> Registry {
    let mut registry = Registry::default();
    registry.register(read::ListDir);
    registry.register(read::ReadFile);
    registry.register(search::Search);
    registry.register(overview::ProjectOverview);
    registry.register(plan::UpdatePlan);
    registry.register(edit::EditFiles);
    registry.register(command::RunCommand);
    registry.register(agent::StartAgent);
    registry
}

use serde::de::DeserializeOwned;
use webgbt_protocol::{ErrorCode, ToolError};

pub fn parse<T: DeserializeOwned>(args: serde_json::Value) -> Result<T, ToolError> {
    let args = if args.is_null() { serde_json::json!({}) } else { args };
    serde_json::from_value(args).map_err(|error| ToolError::new(ErrorCode::InvalidArguments, error.to_string()))
}

pub fn blocking_failed() -> ToolError {
    ToolError::new(ErrorCode::Failed, "The tool failed unexpectedly.")
}
