//! Host-neutral result for programmatic consumers. No transcript, renderer,
//! event stream or media buffers cross this boundary.
use super::{ToolOutput, media_to_text};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

// Missing fields use the Serde default. A present null is producer data.
pub(super) fn deserialize_structured<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Value>, D::Error> {
    Value::deserialize(deserializer).map(Some)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolPayload {
    pub text: String,
    /// Only producer-supplied, machine-readable data. Text resembling JSON
    /// stays text. An explicit JSON null is distinct from an absent value.
    pub structured: Option<Value>,
}

impl From<String> for ToolPayload {
    fn from(text: String) -> Self {
        Self {
            text,
            structured: None,
        }
    }
}

impl From<&str> for ToolPayload {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

impl ToolOutput {
    /// Move successful structured content to the caller without copying it.
    /// A failed tool can only return a diagnostic, never a usable payload.
    pub fn into_payload(self) -> Result<ToolPayload, String> {
        if self.is_error() || self.subagent_interrupted() {
            return Err(self.to_text());
        }
        Ok(match self {
            Self::Text(text) | Self::View { text, .. } => text.into(),
            Self::Structured { content, value, .. } => ToolPayload {
                text: content,
                structured: Some(value),
            },
            Self::Media {
                parts, structured, ..
            } => ToolPayload {
                text: media_to_text(&parts),
                structured,
            },
            other => other.to_text().into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tool_output::MediaPart;
    use serde_json::json;

    #[test]
    fn media_preserves_absence_and_explicit_null_across_the_wire() {
        for structured in [None, Some(Value::Null), Some(json!({"count": 5}))] {
            let output = ToolOutput::Media {
                parts: vec![MediaPart::text("ok")],
                structured: structured.clone(),
                failed: false,
            };
            let bytes = serde_json::to_vec(&output).unwrap();
            let decoded: ToolOutput = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(decoded.into_payload().unwrap().structured, structured);
        }
    }

    #[test]
    fn projects_only_successful_explicit_data() {
        let plain = ToolOutput::Text(r#"{"flag":true}"#.into());
        assert_eq!(plain.into_payload().unwrap().structured, None);

        for failed in [true, false] {
            for output in [
                ToolOutput::Structured {
                    content: "plain".into(),
                    value: Value::Null,
                    failed,
                },
                ToolOutput::Media {
                    parts: vec![MediaPart::text("plain")],
                    structured: Some(json!({"count":42})),
                    failed,
                },
            ] {
                let expected = ToolPayload {
                    text: output.to_text(),
                    structured: output.structured_value().cloned(),
                };
                assert_eq!(
                    output.into_payload(),
                    if failed {
                        Err(expected.text)
                    } else {
                        Ok(expected)
                    }
                );
            }
        }
    }
}
