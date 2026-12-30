//! Versioned types shared by every lane. No I/O here.

pub mod relay;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Version of the result envelope and of the relay format.
pub const VERSION: u32 = 1;

/// Describes a tool to a client.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolSpec {
    pub name: String,
    /// Raised when the arguments or the meaning of the tool change.
    pub version: u32,
    pub title: String,
    pub description: String,
    pub input_schema: Value,
    /// True only when the tool changes nothing. Providers use this to decide
    /// what may run on a plan and what needs a confirmation, so it must be honest.
    pub read_only: bool,
    pub destructive: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolCall {
    pub tool: String,
    #[serde(default)]
    pub args: Value,
}

/// Stable error codes. New codes may be added; existing ones keep their meaning.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    InvalidArguments,
    UnknownTool,
    NotFound,
    OutsideRoot,
    SensitivePath,
    NotPermitted,
    Conflict,
    TooLarge,
    Timeout,
    Busy,
    Paused,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolError {
    pub code: ErrorCode,
    pub message: String,
}

impl ToolError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self { code, message: message.into() }
    }
}

impl std::fmt::Display for ToolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ToolError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    Error,
    AwaitingApproval,
    Running,
    Denied,
    Cancelled,
    Expired,
}

impl Status {
    /// The operation will not change any more.
    pub fn is_final(self) -> bool {
        !matches!(self, Status::AwaitingApproval | Status::Running)
    }
}

/// What a lane gives back to the model.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Reply {
    pub v: u32,
    pub status: Status,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub operation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<ErrorCode>,
    #[serde(default)]
    pub truncated: bool,
    /// How many secret-looking values were removed from the text.
    #[serde(default)]
    pub redactions: u32,
    /// Text for the model.
    pub text: String,
}

impl Reply {
    pub fn error(error: &ToolError) -> Self {
        Self {
            v: VERSION,
            status: Status::Error,
            operation_id: None,
            code: Some(error.code),
            truncated: false,
            redactions: 0,
            text: error.message.clone(),
        }
    }

    /// The reply without its text, for structured output.
    pub fn meta(&self) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        if let Some(map) = value.as_object_mut() {
            map.remove("text");
        }
        value
    }
}
