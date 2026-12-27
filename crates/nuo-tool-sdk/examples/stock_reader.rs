//! Offline stdio v2 example. The quantity is deliberately absent from the
//! display text, so a consumer must use the structured result.
use nuo_tool_sdk::{Tool, ToolContext, ToolError, ToolOutput, plugin_runtime};
use serde_json::{Value, json};
use std::sync::Arc;

struct StockReader;

#[async_trait::async_trait]
impl Tool for StockReader {
    fn name(&self) -> &str {
        "lookup_stock"
    }

    fn description(&self) -> &str {
        "Read available units for a product in the sample catalog."
    }

    fn parameters_schema(&self) -> Value {
        json!({"type":"object","properties":{"sku":{"type":"string"}},
               "required":["sku"],"additionalProperties":false})
    }

    fn output_schema(&self) -> Option<Value> {
        Some(
            json!({"type":"object","properties":{"available":{"type":"integer","minimum":0}},
                    "required":["available"],"additionalProperties":false}),
        )
    }

    async fn execute(&self, _: &ToolContext, args: Value) -> Result<ToolOutput, ToolError> {
        let count = match args["sku"].as_str() {
            Some("A1") => 17,
            Some("B2") => 0,
            _ => return Err(ToolError::invalid_args(self.name(), "unknown product")),
        };
        Ok(ToolOutput::structured(
            "Stock checked",
            json!({"available":count}),
        ))
    }
}

fn main() -> std::io::Result<()> {
    let descriptor = json!([{
        "name": StockReader.name(),
        "description": StockReader.description(),
        "parameters_schema": StockReader.parameters_schema(),
        "output_schema": StockReader.output_schema(),
        "risk_profile":"read_only", "effect_class":"none",
        "exposure":"direct", "scopes":["read_only"]
    }]);
    plugin_runtime::run(&descriptor.to_string(), |_, _, _| {
        Ok(vec![Arc::new(StockReader)])
    })
}
