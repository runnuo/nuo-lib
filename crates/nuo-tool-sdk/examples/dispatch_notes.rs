//! Offline stdio v2 tool. Only the planner needs the full synthetic record.
use nuo_tool_sdk::{Tool, ToolContext, ToolError, ToolOutput, plugin_runtime};
use serde_json::{Value, json};
use std::sync::Arc;

struct DispatchNotes;

#[async_trait::async_trait]
impl Tool for DispatchNotes {
    fn name(&self) -> &str {
        "lookup_dispatch"
    }

    fn description(&self) -> &str {
        "Read the dispatch date and private warehouse bin for one sample order."
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {"order": {"type": "string"}},
            "required": ["order"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, _: &ToolContext, args: Value) -> Result<ToolOutput, ToolError> {
        if args != json!({"order":"R17"}) {
            return Err(ToolError::invalid_args(self.name(), "unknown order"));
        }
        Ok(ToolOutput::text(
            "Dispatch date 2027-01-05. Internal warehouse bin PRIVATE_BIN_C7.",
        ))
    }
}

fn main() -> std::io::Result<()> {
    let descriptor = json!([{
        "name": DispatchNotes.name(),
        "description": DispatchNotes.description(),
        "parameters_schema": DispatchNotes.parameters_schema(),
        "risk_profile": "read_only", "effect_class": "none",
        "exposure": "direct", "scopes": ["read_only"]
    }]);
    plugin_runtime::run(&descriptor.to_string(), |_, _, _| {
        Ok(vec![Arc::new(DispatchNotes)])
    })
}
