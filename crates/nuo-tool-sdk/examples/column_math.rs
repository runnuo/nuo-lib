//! Stdio tool for arithmetic on aggregate values supplied by the model.
//! Only the host retrieves the artifact and checks access.
use nuo_protocol::knowledge::artifact::MAX_ARTIFACT_BYTES;
use nuo_tool_sdk::{Tool, ToolContext, ToolError, ToolOutput, plugin_runtime};
use serde_json::{Value, json};
use std::sync::Arc;

// Each integer needs at least one digit and all but the last need a separator.
const MAX_COUNT: u64 = MAX_ARTIFACT_BYTES.div_ceil(2);
// With 2^27 rows, even i64::MIN on every row fits in 28 digits plus a sign.
const MAX_SUM_LEN: usize = 29;

struct ExactMean;

fn reduced_mean(args: &Value) -> Option<(i128, i128)> {
    let fields = args.as_object()?;
    let decimal = fields.get("sum")?.as_str()?;
    let count = fields.get("count")?.as_u64()?;
    if fields.len() != 2 || decimal.len() > MAX_SUM_LEN || !(1..=MAX_COUNT).contains(&count) {
        return None;
    }
    let sum = decimal.parse::<i128>().ok()?;
    let count = i128::from(count);
    let bounds = i128::from(i64::MIN) * count..=i128::from(i64::MAX) * count;
    if sum.to_string() != decimal || !bounds.contains(&sum) {
        return None;
    }

    let mut divisor = count;
    let mut remainder = (sum % count).abs();
    while remainder != 0 {
        (divisor, remainder) = (remainder, divisor % remainder);
    }
    Some((sum / divisor, count / divisor))
}

#[async_trait::async_trait]
impl Tool for ExactMean {
    fn name(&self) -> &str {
        "exact_mean"
    }

    fn description(&self) -> &str {
        "Compute the reduced mean from integer_column.sum (decimal string) and lines (count)."
    }

    fn parameters_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "sum": {"type": "string", "pattern": "^(0|-?[1-9][0-9]*)$", "maxLength": MAX_SUM_LEN},
                "count": {"type": "integer", "minimum": 1, "maximum": MAX_COUNT}
            },
            "required": ["sum", "count"],
            "additionalProperties": false
        })
    }

    fn output_schema(&self) -> Option<Value> {
        Some(json!({
            "type": "object",
            "properties": {
                "numerator": {"type": "string", "pattern": "^(0|-?[1-9][0-9]*)$", "maxLength": MAX_SUM_LEN},
                "denominator": {"type": "integer", "minimum": 1, "maximum": MAX_COUNT}
            },
            "required": ["numerator", "denominator"],
            "additionalProperties": false
        }))
    }

    async fn execute(&self, _: &ToolContext, args: Value) -> Result<ToolOutput, ToolError> {
        let (numerator, denominator) = reduced_mean(&args).ok_or_else(|| {
            ToolError::invalid_args(
                self.name(),
                "expected a decimal sum of i64 values and a positive row count",
            )
        })?;
        Ok(ToolOutput::structured(
            format!("Exact mean = {numerator}/{denominator}"),
            json!({"numerator": numerator.to_string(), "denominator": denominator}),
        ))
    }
}

fn main() -> std::io::Result<()> {
    let descriptor = json!([{
        "name": ExactMean.name(),
        "description": ExactMean.description(),
        "parameters_schema": ExactMean.parameters_schema(),
        "output_schema": ExactMean.output_schema(),
        "risk_profile": "read_only", "effect_class": "none",
        "exposure": "direct", "scopes": ["read_only"]
    }]);
    plugin_runtime::run(&descriptor.to_string(), |_, _, _| {
        Ok(vec![Arc::new(ExactMean)])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn returns_a_reduced_fraction_without_rounding() -> Result<(), ToolError> {
        for (sum, count, numerator, denominator) in [
            ("10", 6, "5", 3),
            ("-18", 4, "-9", 2),
            ("0", MAX_COUNT, "0", 1),
            ("18446744073709551613", 2, "18446744073709551613", 2),
            ("-18446744073709551616", 2, "-9223372036854775808", 1),
        ] {
            let output = ExactMean
                .execute(
                    &ToolContext::new("mean"),
                    json!({"sum": sum, "count": count}),
                )
                .await?;
            assert_eq!(
                output.to_text(),
                format!("Exact mean = {numerator}/{denominator}")
            );
            assert_eq!(
                output.structured_value(),
                Some(&json!({"numerator": numerator, "denominator": denominator}))
            );
        }
        Ok(())
    }

    #[tokio::test]
    async fn rejects_malformed_or_out_of_range_summaries() {
        for args in [
            json!(["1", 1]),
            json!({"sum": "1"}),
            json!({"count": 1}),
            json!({"sum": "1", "count": 1, "path": "file"}),
            json!({"sum": 1, "count": 1}),
            json!({"sum": "+1", "count": 1}),
            json!({"sum": "01", "count": 1}),
            json!({"sum": "-0", "count": 1}),
            json!({"sum": "1e5", "count": 1}),
            json!({"sum": "9223372036854775808", "count": 1}),
            json!({"sum": "-18446744073709551617", "count": 2}),
            json!({"sum": "9".repeat(MAX_SUM_LEN + 1), "count": 1}),
            json!({"sum": "1", "count": 0}),
            json!({"sum": "1", "count": -1}),
            json!({"sum": "1", "count": 1.5}),
            json!({"sum": "1", "count": MAX_COUNT + 1}),
        ] {
            let result = ExactMean
                .execute(&ToolContext::new("bad"), args.clone())
                .await;
            assert!(
                matches!(result, Err(ToolError::InvalidArguments { .. })),
                "unexpected result for {args}"
            );
        }
    }
}
