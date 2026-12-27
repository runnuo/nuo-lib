use super::{ABI_V4, Value};
use serde::{Deserialize, Deserializer, Serialize};

/// Size of the compact JSON value, including escaping and quotes, in bytes.
pub const MAX_ARTIFACT_BYTES: usize = 16 * 1024;
/// Maximum number of nested arrays and objects, leaving space for the
/// surrounding event, receipt and artifact in the guest's JSON parser.
pub const MAX_ARTIFACT_DEPTH: usize = 32;

/// Untrusted data returned by a read-only tool. Even strings resembling
/// paths and URLs are literal data and confer no access to other resources.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Artifact {
    /// A complete JSON value, including JSON null.
    Json { value: Value },
    /// The value exceeded the byte or nesting limit. No partial JSON is sent.
    TooLarge,
}

impl<'de> Deserialize<'de> for Artifact {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Serde ignores extra fields on internally tagged unit variants.
        // Decode the marker as an empty struct to reject hidden payloads.
        #[derive(Deserialize)]
        #[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
        enum Wire {
            Json { value: Value },
            TooLarge {},
        }
        Ok(match Wire::deserialize(deserializer)? {
            Wire::Json { value } => Self::Json { value },
            Wire::TooLarge {} => Self::TooLarge,
        })
    }
}

impl Artifact {
    pub fn json(value: Value) -> Self {
        let candidate = Self::Json { value };
        if candidate.is_bounded() {
            candidate
        } else {
            Self::TooLarge
        }
    }

    /// Only successful ABI 4 tools can supply structured data. Text is never
    /// parsed to guess a structured result.
    pub fn for_tool(abi: u32, ok: bool, value: Option<Value>) -> Option<Self> {
        if abi == ABI_V4 && ok {
            value.map(Self::json)
        } else {
            None
        }
    }

    pub fn as_json(&self) -> Option<&Value> {
        match self {
            Self::Json { value } => Some(value),
            Self::TooLarge => None,
        }
    }

    pub(super) fn is_bounded(&self) -> bool {
        let Self::Json { value } = self else {
            return true;
        };
        // A fixed sink stops serialization at the first excess byte.
        within_depth(value, MAX_ARTIFACT_DEPTH)
            && serde_json::to_writer(&mut [0; MAX_ARTIFACT_BYTES][..], value).is_ok()
    }
}

fn within_depth(value: &Value, remaining: usize) -> bool {
    match value {
        Value::Array(items) => {
            remaining > 0 && items.iter().all(|v| within_depth(v, remaining - 1))
        }
        Value::Object(map) => remaining > 0 && map.values().all(|v| within_depth(v, remaining - 1)),
        _ => true,
    }
}

// The field must be absent or a tagged object. An explicit null is a JSON
// value only inside the Json variant.
pub(super) fn deserialize_present<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Artifact>, D::Error> {
    Artifact::deserialize(deserializer).map(Some)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ABI, ABI_V3, Action, Receipt, dispatch_v3, dispatch_v4, json};

    #[test]
    fn for_tool_preserves_json_null_and_never_promotes_failed_or_legacy_results() {
        for item in [
            Value::Null,
            json!(false),
            json!([{"answer": 42}]),
            json!("你好"),
        ] {
            let artifact = Artifact::for_tool(ABI_V4, true, Some(item.clone())).unwrap();
            assert_eq!(artifact.as_json(), Some(&item));
            let raw = serde_json::to_value(&artifact).unwrap();
            assert_eq!(raw, json!({"kind":"json", "value":item}));
            assert_eq!(serde_json::from_value::<Artifact>(raw).unwrap(), artifact);
        }
        for abi in [1, ABI, ABI_V3, ABI_V4 + 1] {
            assert!(Artifact::for_tool(abi, true, Some(json!({}))).is_none());
        }
        assert!(Artifact::for_tool(ABI_V4, true, None).is_none());
        assert!(Artifact::for_tool(ABI_V4, false, Some(Value::Null)).is_none());
    }

    #[test]
    fn limits_count_encoded_bytes_and_nested_containers_without_truncating() {
        let exact = "\n".repeat(MAX_ARTIFACT_BYTES / 2 - 1);
        assert!(Artifact::json(json!(exact)).as_json().is_some());
        let too_large = Artifact::json(json!(format!("{exact}a")));
        assert_eq!(too_large, Artifact::TooLarge);
        assert!(too_large.as_json().is_none());
        assert_eq!(
            serde_json::to_value(too_large).unwrap(),
            json!({"kind":"too_large"})
        );
        let mut deep = Value::Null;
        for _ in 0..MAX_ARTIFACT_DEPTH {
            deep = json!([deep]);
        }
        assert!(Artifact::json(deep.clone()).as_json().is_some());
        assert_eq!(Artifact::json(json!({"extra":deep})), Artifact::TooLarge);
    }

    #[test]
    fn closed_artifact_forms_cannot_request_external_access() {
        for invalid in [
            Value::Null,
            json!({"kind":"path","path":"secret"}),
            json!({"kind":"json","value":null,"uri":"file:///secret"}),
            json!({"kind":"json"}),
            json!({"kind":"too_large","value":[1]}),
        ] {
            assert!(
                serde_json::from_value::<Receipt>(json!({
                    "role":"explore", "tool":"read", "ok":true, "artifact":invalid
                }))
                .is_err(),
                "{invalid}"
            );
        }
    }

    #[test]
    fn only_successful_abi4_tool_receipts_can_reach_the_guest_with_data() {
        let mut event = json!({
            "abi":ABI_V4,"instance":"test","cycle":1,"started":1,"now":1,
            "objective":"Check","settings":null,"state":null,"pages":[],"remaining":1,
            "results":[{"role":"explore","tool":"read","ok":true,
                "artifact":{"kind":"json","value":null}}]
        });
        let mut buf = serde_json::to_vec(&event).unwrap();
        assert!(
            dispatch_v4(&mut buf, |event| {
                let value = event.results[0].artifact.as_ref().unwrap().as_json();
                assert_eq!(value, Some(&Value::Null));
                Action::fail(event, "done")
            })
            .is_some()
        );
        for (field, value) in [
            ("tool", Value::Null),
            ("ok", json!(false)),
            ("human_choice", json!("Yes")),
            (
                "artifact",
                json!({"kind":"json","value":"x".repeat(MAX_ARTIFACT_BYTES)}),
            ),
        ] {
            let mut bad = event.clone();
            bad["results"][0][field] = value;
            let mut buf = serde_json::to_vec(&bad).unwrap();
            assert!(dispatch_v4(&mut buf, |_| panic!("should reject invalid receipt")).is_none());
        }
        event["abi"] = ABI_V3.into();
        let mut buf = serde_json::to_vec(&event).unwrap();
        assert!(dispatch_v3(&mut buf, |_| panic!("should reject ABI 4 data")).is_none());
        event["results"][0]
            .as_object_mut()
            .unwrap()
            .remove("artifact");
        let receipt: Receipt = serde_json::from_value(event["results"][0].clone()).unwrap();
        assert_eq!(
            serde_json::to_string(&receipt).unwrap(),
            r#"{"role":"explore","answer":null,"observation":null,"tool":"read","ok":true}"#
        );
        let mut buf = serde_json::to_vec(&event).unwrap();
        assert!(dispatch_v3(&mut buf, |e| Action::fail(e, "ok")).is_some());
    }
}
