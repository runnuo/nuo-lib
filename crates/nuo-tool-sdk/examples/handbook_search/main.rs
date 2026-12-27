//! A versioned, public handbook compiled into the reader. No filesystem or network access.
mod sections;

use nuo_tool_sdk::{
    Tool, ToolContext, ToolError, ToolOutput, plugin_protocol::LOCAL_RETRIEVAL_V1, plugin_runtime,
};
use serde_json::{Value, json};
use std::sync::Arc;

struct Handbook;

#[async_trait::async_trait]
impl Tool for Handbook {
    fn name(&self) -> &str {
        sections::NAME
    }

    fn description(&self) -> &str {
        "Search the public bilingual payments handbook for cited sections."
    }

    fn parameters_schema(&self) -> Value {
        json!({"type":"object","properties":{
            "query":{"type":"string","minLength":1,"maxLength":16384},
            "limit":{"type":"integer","minimum":1,"maximum":20}},
            "required":["query"],"additionalProperties":false})
    }

    fn output_schema(&self) -> Option<Value> {
        Some(json!({"type":"array","maxItems":20,"items":{
            "type":"object","properties":{"citation":{"type":"string"},"text":{"type":"string"}},
            "required":["citation","text"],"additionalProperties":false}}))
    }

    async fn execute(&self, _: &ToolContext, args: Value) -> Result<ToolOutput, ToolError> {
        Ok(ToolOutput::structured(
            "Handbook sections",
            json!(sections::search(args)?),
        ))
    }
}

fn main() -> std::io::Result<()> {
    let descriptor = json!([{
        "name": Handbook.name(),
        "description": Handbook.description(),
        "parameters_schema": Handbook.parameters_schema(),
        "output_schema": Handbook.output_schema(),
        "risk_profile":"read_only", "effect_class":"none",
        "exposure":"direct", "scopes":["read_only"],
        "speculative_safe":true, "capability_tags":[LOCAL_RETRIEVAL_V1]
    }]);
    plugin_runtime::run(&descriptor.to_string(), |_, _, _| {
        Ok(vec![Arc::new(Handbook)])
    })
}
