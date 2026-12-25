//! A guest decides one action from an immutable event. It owns no threads,
//! credentials, clocks or persistent storage. The host enforces every limit.
#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]
use serde::{Deserialize, Serialize};
pub use serde_json::{Value, json};
pub const ABI: u32 = 2;
pub const ABI_V3: u32 = 3;
pub const WORKFLOW_REPORT_VERSION: u32 = 1;
pub const MAX_STATE: usize = 64 * 1024;
pub const MAX_INPUT: usize = 512 * 1024;
pub const MAX_OUTPUT: usize = 96 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub abi: u32,
    pub instance: String,
    pub cycle: u64,
    pub started: i64,
    pub now: i64,
    pub interval_secs: Option<u32>,
    pub objective: String,
    pub settings: Value,
    pub state: Value,
    /// Each URL permits at most one direct check per cycle.
    pub pages: Vec<String>,
    /// Remaining agent invocations. Direct checks have a separate allowance.
    pub remaining: u32,
    pub results: Vec<Receipt>,
    /// Only for packages explicitly accepting change notifications.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<Change>,
}

/// A hint to recheck local evidence. No upstream content or tool rights.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Change {
    pub source: String,
    pub attempt: u64,
    pub at: i64,
    pub keys: Vec<String>,
}

/// Bounded host-observed read outcome for a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadStatus {
    Confirmed,
    NotCalled,
    Truncated,
    InvalidArticle,
    InvalidSequence,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Receipt {
    pub role: String,
    pub answer: Option<String>,
    pub observation: Option<Observation>,
    /// Present only when the workflow manifest opts into `receipt_diagnostics = true`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_status: Option<ReadStatus>,
    /// Host-attested Unix timestamp (seconds) when the task settled or page was read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<i64>,
    /// Present on ABI 3 `Action::Tool` receipts: canonical tool name executed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tool: Option<String>,
    /// Present on ABI 3 `Action::Tool` and `Action::AwaitHuman` receipts: whether
    /// the host operation succeeded (`Some(true)`) or failed/was declined (`Some(false)`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ok: Option<bool>,
    /// Present on ABI 3 `Action::AwaitHuman` receipts: selected option label, or
    /// `None` if cancelled or unavailable in autonomous/scheduled execution.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub human_choice: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Observation {
    pub url: String,
    pub digest: String,
    pub quoted_fields: Vec<String>,
}

/// Semantic verification status of a conclusion or diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    Verified,
    /// Completed non-receipt workflow verdict (e.g. code review or local audit)
    /// that does not claim host-attested external read receipts.
    Reported,
    Conflict,
    Expired,
    Truncated,
    Unverified,
    Missing,
}

/// Read receipt status recorded on one evidence item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptStatus {
    Confirmed,
    NotCalled,
    Truncated,
    InvalidArticle,
    InvalidSequence,
    Missing,
}

impl From<ReadStatus> for ReceiptStatus {
    fn from(value: ReadStatus) -> Self {
        match value {
            ReadStatus::Confirmed => Self::Confirmed,
            ReadStatus::NotCalled => Self::NotCalled,
            ReadStatus::Truncated => Self::Truncated,
            ReadStatus::InvalidArticle => Self::InvalidArticle,
            ReadStatus::InvalidSequence => Self::InvalidSequence,
        }
    }
}

/// One traceable source observation backing a conclusion or explaining rejection.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EvidenceRecord {
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quote: Option<String>,
    #[serde(default)]
    pub quote_verified: bool,
    pub receipt_status: ReceiptStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_digest: Option<String>,
    pub observed_at: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// When true, visible only to the local owner and stripped from remote
    /// shared report actions and public exports.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owner_only: bool,
}

/// One conclusion (verified, conflicted, expired, truncated, unverified, or missing).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Conclusion {
    pub key: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    pub status: EvidenceStatus,
    #[serde(default)]
    pub changed: bool,
    pub evidence_cycle: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<EvidenceRecord>,
    /// When true, visible only to the local owner and stripped from remote
    /// shared report actions and public exports.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owner_only: bool,
}

/// Source-level or cycle-level diagnostic entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReportDiagnostic {
    pub status: EvidenceStatus,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub receipt_status: Option<ReceiptStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub observed_at: Option<i64>,
    /// When true, visible only to the local owner and stripped from remote
    /// shared report actions and public exports.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owner_only: bool,
}

/// Bounded, self-contained structured report persisted per cycle by the host.
///
/// `summary` is public-facing and included in shared reports and exports;
/// never place owner-private prompts, unapproved nominations, or secrets in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StructuredReport {
    pub version: u32,
    pub cycle: u64,
    #[serde(default)]
    pub deferred: bool,
    #[serde(default)]
    pub review_required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub milestone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub conclusions: Vec<Conclusion>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub diagnostics: Vec<ReportDiagnostic>,
}

/// Independent model work. Results always follow the input order.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Run {
    pub role: String,
    pub prompt: String,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Priority {
    Low,
    Normal,
    High,
}

/// An explicit change candidate. Reports never implicitly become findings.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Finding {
    pub key: String,
    pub summary: String,
    pub url: String,
    pub priority: Priority,
}

/// One selectable choice presented to a live operator by ABI 3 `Action::AwaitHuman`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HumanOption {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
}

/// `read` requests a model-free check of one owner-authorized page.
/// `run` invokes a single approved role in an isolated child.
/// `tool` (ABI 3) executes one deterministic read-only tool admitted to `role`.
/// `await_human` (ABI 3) asks the live interactive operator a bounded choice.
#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    Batch {
        runs: Vec<Run>,
    },
    Run {
        role: String,
        prompt: String,
    },
    Read {
        role: String,
        url: String,
    },
    Tool {
        role: String,
        tool: String,
        arguments: Value,
    },
    AwaitHuman {
        prompt: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        header: Option<String>,
        options: Vec<HumanOption>,
    },
    Commit {
        state: Value,
        report: String,
        success: bool,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        findings: Vec<Finding>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        structured_report: Option<StructuredReport>,
    },
}

impl Action {
    pub fn fail(event: &Event, reason: impl Into<String>) -> Self {
        Self::Commit {
            state: event.state.clone(),
            report: reason.into(),
            success: false,
            findings: vec![],
            structured_report: None,
        }
    }
}

/// The host creates a fresh instance for each call. One owned vector holds
/// input, then output, so guests never dereference host-controlled pointers.
#[doc(hidden)]
pub fn dispatch(buffer: &mut Vec<u8>, decide: fn(&Event) -> Action) -> Option<i64> {
    dispatch_abi(buffer, ABI, decide)
}

#[doc(hidden)]
pub fn dispatch_v3(buffer: &mut Vec<u8>, decide: fn(&Event) -> Action) -> Option<i64> {
    dispatch_abi(buffer, ABI_V3, decide)
}

fn dispatch_abi(
    buffer: &mut Vec<u8>,
    expected_abi: u32,
    decide: fn(&Event) -> Action,
) -> Option<i64> {
    let event: Event = serde_json::from_slice(buffer).ok()?;
    if event.abi != expected_abi {
        return None;
    }
    let result = decide(&event);
    *buffer = serde_json::to_vec(&result).ok()?;
    if buffer.len() > MAX_OUTPUT {
        return None;
    }
    Some(((buffer.as_ptr() as u32 as i64) << 32) | buffer.len() as i64)
}

#[macro_export]
macro_rules! export_app {
    ($decide:path) => {
        #[cfg(target_arch = "wasm32")]
        mod wasm_exports {
            use super::*;
            std::thread_local! {
                static BUFFER: std::cell::RefCell<Vec<u8>> = const {std::cell::RefCell::new(Vec::new())};
            }
            #[unsafe(no_mangle)]
            pub extern "C" fn nuo_input(len: u32) -> u32 {
                if len as usize > $crate::MAX_INPUT {
                    return 0;
                }
                BUFFER.with_borrow_mut(|v| {
                    v.resize(len as usize, 0);
                    v.as_mut_ptr() as u32
                })
            }
            #[unsafe(no_mangle)]
            pub extern "C" fn nuo_decide() -> i64 {
                BUFFER.with_borrow_mut(|v| $crate::dispatch(v, $decide).unwrap_or(0))
            }
        }
    };
}

#[macro_export]
macro_rules! export_app_v3 {
    ($decide:path) => {
        #[cfg(target_arch = "wasm32")]
        mod wasm_exports {
            use super::*;
            std::thread_local! {
                static BUFFER: std::cell::RefCell<Vec<u8>> = const {std::cell::RefCell::new(Vec::new())};
            }
            #[unsafe(no_mangle)]
            pub extern "C" fn nuo_input(len: u32) -> u32 {
                if len as usize > $crate::MAX_INPUT {
                    return 0;
                }
                BUFFER.with_borrow_mut(|v| {
                    v.resize(len as usize, 0);
                    v.as_mut_ptr() as u32
                })
            }
            #[unsafe(no_mangle)]
            pub extern "C" fn nuo_decide() -> i64 {
                BUFFER.with_borrow_mut(|v| $crate::dispatch_v3(v, $decide).unwrap_or(0))
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi3_actions_and_receipts_roundtrip_without_changing_abi2_json() {
        let abi2_receipt = Receipt {
            role: "explore".into(),
            answer: Some("ok".into()),
            observation: None,
            read_status: None,
            observed_at: None,
            tool: None,
            ok: None,
            human_choice: None,
        };
        let raw = serde_json::to_value(&abi2_receipt).unwrap();
        assert!(raw.get("tool").is_none());
        assert!(raw.get("ok").is_none());
        assert!(raw.get("human_choice").is_none());

        let tool_action = Action::Tool {
            role: "explore".into(),
            tool: "find_files".into(),
            arguments: json!({"pattern": "*.rs"}),
        };
        let encoded = serde_json::to_string(&tool_action).unwrap();
        let decoded: Action = serde_json::from_str(&encoded).unwrap();
        assert!(matches!(decoded, Action::Tool { ref tool, .. } if tool == "find_files"));

        let human_action = Action::AwaitHuman {
            prompt: "Proceed with release?".into(),
            header: Some("Release gate".into()),
            options: vec![
                HumanOption {
                    label: "Approve".into(),
                    description: Some("Continue".into()),
                },
                HumanOption {
                    label: "Abort".into(),
                    description: None,
                },
            ],
        };
        let encoded = serde_json::to_string(&human_action).unwrap();
        let decoded: Action = serde_json::from_str(&encoded).unwrap();
        assert!(matches!(decoded, Action::AwaitHuman { ref options, .. } if options.len() == 2));

        let event = Event {
            abi: ABI_V3,
            instance: "test".into(),
            cycle: 1,
            started: 100,
            now: 100,
            interval_secs: None,
            objective: "Check".into(),
            settings: Value::Null,
            state: Value::Null,
            pages: vec![],
            remaining: 2,
            results: vec![],
            change: None,
        };
        let mut buf = serde_json::to_vec(&event).unwrap();
        assert!(dispatch(&mut buf.clone(), |e| Action::fail(e, "nope")).is_none());
        let packed = dispatch_v3(&mut buf, |e| Action::fail(e, "v3-ok")).unwrap();
        let len = (packed as u64) as u32 as usize;
        assert_eq!(len, buf.len());
    }
}
