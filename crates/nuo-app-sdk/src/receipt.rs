//! The only projection of deterministic tool results into workflow events.
use super::{Artifact, Event, Receipt, Value};

const MAX_TOOL_TEXT_BYTES: usize = 16 * 1024;

impl Event {
    /// Append the presentation and machine-readable channels independently.
    /// This never creates a page observation or attests the truth of tool data.
    pub fn push_tool_result(
        &mut self,
        role: String,
        tool: String,
        ok: bool,
        mut text: String,
        structured: Option<Value>,
        observed_at: Option<i64>,
    ) {
        text.truncate(text.floor_char_boundary(MAX_TOOL_TEXT_BYTES));
        self.results.push(Receipt {
            role,
            answer: Some(text),
            observed_at,
            tool: Some(tool),
            ok: Some(ok),
            artifact: Artifact::for_tool(self.abi, ok, structured),
            ..Receipt::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ABI_V3, ABI_V4, json};

    #[test]
    fn presentation_and_data_have_independent_limits_and_versioning() {
        for (abi, ok, expected) in [
            (ABI_V3, true, None),
            (ABI_V4, false, None),
            (ABI_V4, true, Some(json!({"rows":[1]}))),
        ] {
            let mut event: Event = serde_json::from_value(json!({
                "abi":abi, "instance":"test","cycle":1,"started":0,"now":1,
                "objective":"audit","settings":{},"state":null,"pages":[],"remaining":1,"results":[]
            }))
            .unwrap();
            let text = "a".repeat(MAX_TOOL_TEXT_BYTES - 1);
            event.push_tool_result(
                "reader".into(),
                "query".into(),
                ok,
                format!("{text}界"),
                Some(json!({"rows":[1]})),
                Some(1),
            );
            let receipt = &event.results[0];
            assert!(receipt.valid_for_abi(abi));
            assert_eq!(receipt.answer.as_ref(), Some(&text));
            assert_eq!(
                receipt.artifact.as_ref().and_then(Artifact::as_json),
                expected.as_ref()
            );
            assert!(receipt.observation.is_none());
        }
    }
}
