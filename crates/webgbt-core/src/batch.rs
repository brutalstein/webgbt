//! Many calls started by one, side by side. Each stays an operation of its own.

use std::sync::Arc;

use serde::Deserialize;
use serde_json::{Value, json};
use webgbt_protocol::{ErrorCode, Reply, Status, ToolCall, ToolError, ToolSpec};

use crate::engine::{Engine, Operation, SubmitOptions};
use crate::tool::{Capability, Context, Lane, Need, Output, Plan, RunFuture, Shorten, Tool};
use crate::{Config, display};

pub const RUN_MANY: &str = "run_many";
pub const READ_MANY: &str = "read_many";
const MAX_CALLS: usize = 20;
/// Smallest and largest share of a batch's text that one result may have.
const SHARE: (usize, usize) = (2 * 1024, 24 * 1024);

/// Made for one call, because it submits in the name of that call's connection.
pub(crate) struct Batch {
    pub engine: Engine,
    pub connection: String,
    pub options: SubmitOptions,
    pub read_only: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Args {
    calls: Vec<ToolCall>,
}

/// How one call of the batch stands.
enum Part {
    Refused(Reply),
    Started(Arc<Operation>),
}

pub(crate) fn specs(writes: bool) -> Vec<ToolSpec> {
    let spec = |name: &str, title: &str, description: &str, read_only: bool| ToolSpec {
        name: name.into(),
        version: 1,
        title: title.into(),
        description: description.into(),
        input_schema: json!({
            "type": "object",
            "properties": {
                "calls": {
                    "type": "array",
                    "minItems": 1,
                    "maxItems": MAX_CALLS,
                    "items": {
                        "type": "object",
                        "properties": { "tool": { "type": "string" }, "args": { "type": "object" } },
                        "required": ["tool", "args"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["calls"],
            "additionalProperties": false
        }),
        read_only,
        destructive: !read_only,
    };
    let read = spec(
        READ_MANY,
        "Look at many things at once",
        "Run up to 20 calls of the reading tools side by side and get all results together. Prefer this to single calls.",
        true,
    );
    let run = spec(
        RUN_MANY,
        "Do many things at once",
        "Run up to 20 calls of any tools side by side: commands, edits, agents. They start together, so none may need another's result.",
        false,
    );
    if writes { vec![read, run] } else { vec![read] }
}

impl Tool for Batch {
    fn spec(&self) -> ToolSpec {
        let name = if self.read_only { READ_MANY } else { RUN_MANY };
        specs(true).into_iter().find(|spec| spec.name == name).expect("listed above")
    }
    fn need(&self) -> Need {
        Need::Read
    }
    fn lane(&self, _: &Plan) -> Lane {
        Lane::Batch
    }

    fn plan(&self, _: &Arc<Config>, args: Value) -> Result<Plan, ToolError> {
        let invalid = |text: String| ToolError::new(ErrorCode::InvalidArguments, text);
        let args: Args = serde_json::from_value(args).map_err(|e| invalid(e.to_string()))?;
        if args.calls.is_empty() || args.calls.len() > MAX_CALLS {
            return Err(invalid(format!("Give 1 to {MAX_CALLS} calls.")));
        }
        for call in &args.calls {
            let name = display::shorten(&call.tool, 60);
            let Some(read_only) = self.engine.reads_only(&call.tool) else {
                return Err(invalid(format!("'{name}' cannot be part of a batch. Nothing was started.")));
            };
            if self.read_only && !read_only {
                return Err(invalid(format!("'{name}' changes things, so it belongs in {RUN_MANY}. Nothing was started.")));
            }
        }
        Ok(Plan {
            capability: Capability::Batch,
            summary: format!("{} calls side by side", args.calls.len()),
            preview: String::new(),
            warnings: vec![],
            data: Box::new(args.calls),
        })
    }

    fn run<'a>(&'a self, context: Context, plan: &'a Plan) -> RunFuture<'a> {
        Box::pin(async move {
            let calls = plan.data.downcast_ref::<Vec<ToolCall>>().cloned().unwrap_or_default();
            let share = (context.config.limits.reply_bytes * 2 / calls.len().max(1)).clamp(SHARE.0, SHARE.1);
            let options = SubmitOptions { no_wait: true, reply_bytes: Some(share), ..self.options.clone() };
            let starting: Vec<_> = calls
                .iter()
                .cloned()
                .map(|call| {
                    let (engine, connection, options) = (self.engine.clone(), self.connection.clone(), options.clone());
                    tokio::spawn(async move { engine.start(&connection, call, options).await })
                })
                .collect();
            let mut parts = Vec::new();
            for (start, call) in starting.into_iter().zip(&calls) {
                let part = match start.await {
                    Ok(Ok(operation)) => Part::Started(operation),
                    Ok(Err(error)) => Part::Refused(Reply::error(&error)),
                    Err(_) => Part::Refused(Reply::error(&ToolError::new(ErrorCode::Failed, "The tool failed unexpectedly."))),
                };
                parts.push((call.tool.clone(), part));
            }
            let parts = Arc::new(parts);
            context.live.show({
                let parts = parts.clone();
                move || render(&parts, share)
            });
            let operations = || parts.iter().filter_map(|(_, part)| if let Part::Started(o) = part { Some(o) } else { None });
            let all = async {
                for operation in operations() {
                    operation.settled().await;
                }
            };
            tokio::select! {
                () = all => {}
                () = context.cancel.cancelled() => operations().for_each(|o| o.stop()),
            }
            let text = render(&parts, share);
            operations().for_each(|o| o.deliver());
            let ok = parts.iter().any(|(_, part)| matches!(part, Part::Started(o) if matches!(o.status(), Status::Ok | Status::Running)));
            Ok(Output { ok, text, shorten: Shorten::Fits, truncated: false, redactions: 0 })
        })
    }
}

fn render(parts: &[(String, Part)], share: usize) -> String {
    let mut out = String::new();
    for (index, (tool, part)) in parts.iter().enumerate() {
        let reply = match part {
            Part::Refused(reply) => reply.clone(),
            Part::Started(operation) => operation.reply(1, share),
        };
        let status = serde_json::to_value(reply.status).ok().and_then(|s| s.as_str().map(String::from)).unwrap_or_default();
        let id = reply.operation_id.map(|id| format!(" ({id})")).unwrap_or_default();
        out.push_str(&format!("## {}. {}: {status}{id}\n{}\n\n", index + 1, display::shorten(tool, 60), reply.text.trim_end()));
    }
    out
}
