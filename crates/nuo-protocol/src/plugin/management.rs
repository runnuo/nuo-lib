//! Local owner control over existing workflows.
use super::{inputs::Values, runtime::WorkflowRuntime};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Change {
    View,
    Pause,
    Edit,
    Resume,
    Archive,
    Answer,
    SubmitForm,
    CancelWait,
}

impl Change {
    pub fn is_wait(self) -> bool {
        matches!(self, Self::Answer | Self::SubmitForm | Self::CancelWait)
    }
}

pub(super) fn valid_review_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowChange {
    pub schedule: String,
    pub operation: Change,
    #[serde(default, deserialize_with = "unique_values")]
    pub values: Values,
    pub confirm: Option<String>,
}

// Reject ambiguous raw owner requests before a map could overwrite a
// reviewed field, including two spellings that decode to the same key.
fn unique_values<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<Values, D::Error> {
    struct UniqueValues;
    impl<'de> serde::de::Visitor<'de> for UniqueValues {
        type Value = Values;
        fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            formatter.write_str("unique workflow field names")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(self, mut map: M) -> Result<Values, M::Error> {
            let mut values = Values::new();
            while let Some((key, value)) = map.next_entry::<String, String>()? {
                if values.insert(key, value).is_some() {
                    return Err(serde::de::Error::custom("duplicate workflow input"));
                }
            }
            Ok(values)
        }
    }
    deserializer.deserialize_map(UniqueValues)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RunSummary {
    pub attempt: u64,
    pub started: jiff::Timestamp,
    pub finished: jiff::Timestamp,
    pub outcome: super::runtime::WorkflowOutcome,
    pub changes: Option<usize>,
    pub report: Option<String>,
    pub truncated: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub structured: Option<super::report::WorkflowReport>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeReview {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wait: Option<crate::workflow::HumanWait>,
    /// Omitted by older servers and when the pinned revision is unavailable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub execution: Option<super::execution::WorkflowExecution>,
    pub request: WorkflowChange,
    pub digest: String,
    pub current: String,
    pub proposed: Option<String>,
    pub defaults: Values,
    pub runtime: WorkflowRuntime,
    pub history: Vec<RunSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub retention: Option<super::history::HistoryRetention>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest_diff: Option<super::report::WorkflowReportDiff>,
    pub notices: Vec<String>,
    pub confirm: Option<String>,
    pub applied: bool,
}

impl ChangeReview {
    /// Compare the exact question and answer before sending a client request.
    /// The host still enforces identity, expiry and atomic consumption.
    pub fn matches_wait(&self, request: &WorkflowChange) -> bool {
        let Some(wait) = &self.wait else { return false };
        self.request.schedule == request.schedule
            && wait.validate().is_ok()
            && request.values.get("wait") == Some(&wait.id)
            && match request.operation {
                Change::CancelWait => request.values.len() == 1,
                Change::SubmitForm => wait.form_values(&request.values).is_ok(),
                Change::Answer => {
                    request.values.len() == 2
                        && request
                            .values
                            .get("choice")
                            .is_some_and(|label| wait.options.iter().any(|o| &o.label == label))
                }
                _ => false,
            }
    }

    /// A preview must echo the exact proposed resolution and identify the
    /// pending question. An applied receipt consumes both question and token.
    pub fn matches_wait_reply(&self, request: &WorkflowChange) -> bool {
        if !request.operation.is_wait()
            || self.request.operation != request.operation
            || self.request.schedule != request.schedule
            || self.request.values != request.values
            || self.request.confirm.is_some()
        {
            return false;
        }
        if !valid_review_id(&self.digest) {
            return false;
        }
        match &request.confirm {
            Some(token) => {
                valid_review_id(token)
                    && self.applied
                    && self.confirm.is_none()
                    && self.wait.is_none()
            }
            None => {
                !self.applied
                    && self.runtime.state == super::runtime::WorkflowState::Waiting
                    && self.confirm.as_deref().is_some_and(valid_review_id)
                    && self.matches_wait(request)
            }
        }
    }

    /// All pending decisions use the same time window. Applied replies have
    /// already consumed the wait and can arrive after the window closes.
    pub fn matches_wait_reply_at(&self, request: &WorkflowChange, now: jiff::Timestamp) -> bool {
        self.matches_wait_reply(request) && self.wait.as_ref().is_none_or(|w| w.is_open(now))
    }

    /// Show the precise decision and its consequences beside the confirmation control.
    pub fn wait_notice(&self) -> Option<String> {
        if !self.matches_wait_reply(&self.request) {
            return None;
        }
        let id = &self.wait.as_ref()?.id;
        Some(match self.request.operation {
            Change::Answer => format!(
                "Send {:?} for wait {id}. Further work may incur charges.",
                self.request.values.get("choice")?
            ),
            Change::SubmitForm => {
                let wait = self.wait.as_ref()?;
                let values = wait.form_values(&self.request.values).ok()?;
                let summary = wait
                    .fields
                    .iter()
                    .map(|f| format!("{}={:?}", f.key(), values[f.key()]))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!(
                    "Submit {summary} to workflow {} for wait {id}. Further work may incur charges.",
                    self.request.schedule
                )
            }
            Change::CancelWait => {
                format!("Cancel wait {id} and end this run. Existing charges remain.")
            }
            _ => return None,
        })
    }

    /// Shared by plain-text reviews and clients rendering history separately.
    pub fn details(&self) -> Vec<String> {
        let mut lines = Vec::new();
        if let Some(wait) = &self.wait {
            if wait.validate().is_err() {
                lines.push("Invalid pending question".into());
            } else {
                lines.push(format!(
                    "Waiting for owner · {} · expires {}",
                    wait.id, wait.expires_at
                ));
                if let Some(header) = &wait.header {
                    lines.push(format!("Workflow · {header}"));
                }
                lines.extend(wait.prompt.lines().map(|s| format!("Question | {s}")));
                if wait.is_form() {
                    lines.push(format!("Form · workflow revision {}", self.digest));
                    for field in &wait.fields {
                        lines.push(format!(
                            "Field | field.{} · {}",
                            field.key(),
                            field.description()
                        ));
                    }
                }
                for option in &wait.options {
                    lines.push(match &option.description {
                        Some(text) => format!("Choice | {} · {text}", option.label),
                        None => format!("Choice | {}", option.label),
                    });
                }
            }
        }
        if let Some(execution) = self.execution {
            lines.extend(execution.lines());
        }
        lines.extend(self.runtime.details());
        lines
    }

    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "{} · {}",
            self.request.schedule,
            self.runtime.summary()
        )];
        lines.extend(self.details());
        if let Some(retention) = &self.retention {
            lines.push(retention.summary());
        }
        if let Some(diff) = &self.latest_diff {
            lines.extend(diff.lines());
        }
        for run in &self.history {
            lines.push(format!(
                "Run {} · {} · {:?} · {} changes",
                run.attempt,
                run.finished,
                run.outcome,
                run.changes.unwrap_or_default()
            ));
            if let Some(structured) = &run.structured {
                lines.extend(
                    structured
                        .lines()
                        .into_iter()
                        .map(|line| format!("Report | {line}")),
                );
                if run.truncated {
                    lines.push("Report truncated".into());
                }
            } else if let Some(detail) = &run.report {
                lines.extend(
                    detail
                        .lines()
                        .map(|line| format!("Report | {}", line.replace(char::is_control, " "))),
                );
                if run.truncated {
                    lines.push("Report truncated".into());
                }
            }
        }
        lines.extend(self.notices.iter().cloned());
        if !self.current.is_empty() {
            lines.push("Current configuration".into());
            lines.extend(self.current.lines().map(String::from));
        }
        if let Some(after) = &self.proposed {
            lines.push("Configuration diff".into());
            let before: Vec<_> = self.current.lines().collect();
            let next: Vec<_> = after.lines().collect();
            let prefix = before.iter().zip(&next).take_while(|(a, b)| a == b).count();
            let suffix = before[prefix..]
                .iter()
                .rev()
                .zip(next[prefix..].iter().rev())
                .take_while(|(a, b)| a == b)
                .count();
            lines.extend(
                before[prefix..before.len() - suffix]
                    .iter()
                    .map(|line| format!("- {line}")),
            );
            lines.extend(
                next[prefix..next.len() - suffix]
                    .iter()
                    .map(|line| format!("+ {line}")),
            );
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn form_commands_are_closed_and_cannot_duplicate_a_field() {
        let valid = r#"{"schedule":"dispatch","operation":"submit_form","values":{"wait":"id","field.team":"Orchid"}}"#;
        assert!(serde_json::from_str::<WorkflowChange>(valid).is_ok());
        for invalid in [
            valid.replace(r#""Orchid""#, r#""Orchid","field.\u0074eam":"other""#),
            valid.replace("submit_form", "run_command"),
            valid.replace(r#""values":"#, r#""execute":true,"values":"#),
            valid.replace(r#""Orchid""#, "42"),
        ] {
            assert!(serde_json::from_str::<WorkflowChange>(&invalid).is_err());
        }
    }

    #[test]
    fn answer_and_cancel_require_a_live_wait_and_a_bound_preview() {
        use crate::workflow::{Choice, HumanWait};
        let wait = HumanWait::new(
            "Publish the draft?".into(),
            None,
            ["Keep", "Discard"]
                .map(|label| Choice {
                    label: label.into(),
                    description: None,
                })
                .into(),
            "2026-12-01T00:00:01Z".parse().unwrap(),
            "2026-12-01T00:05:00Z".parse().unwrap(),
        )
        .unwrap();
        for operation in [Change::Answer, Change::CancelWait] {
            let mut request = WorkflowChange {
                operation,
                schedule: "draft".into(),
                values: [("wait".into(), wait.id.clone())].into(),
                confirm: None,
            };
            if operation == Change::Answer {
                request.values.insert("choice".into(), "Keep".into());
            }
            let preview: ChangeReview = serde_json::from_value(json!({
                "request":request, "wait":wait, "digest":"a".repeat(64), "current":"",
                "defaults":{}, "history":[], "notices":[], "applied":false, "confirm":"b".repeat(64),
                "runtime":{"state":"waiting","attempts":1,
                    "usage":{"tasks":0,"requests":0,"tokens":0,"cost_nano_usd":0,
                             "incomplete":false,"recent_tasks":[]}}
            })).unwrap();
            let valid = |r: &ChangeReview| r.matches_wait_reply_at(&request, wait.issued_at);
            assert!(valid(&preview));
            assert!(
                !preview.matches_wait_reply_at(&request, "2026-12-01T00:00:00Z".parse().unwrap())
            );
            assert!(!preview.matches_wait_reply_at(&request, wait.expires_at));
            let mut stale = preview.clone();
            stale.runtime.state = super::super::runtime::WorkflowState::Finished;
            assert!(!valid(&stale));
            let mut invalid = preview.clone();
            invalid.confirm = Some("bad token".into());
            assert!(!valid(&invalid));
            let mut invalid = preview;
            invalid.digest = "wrong revision".into();
            assert!(!valid(&invalid));
        }
    }

    #[test]
    fn wait_review_binds_the_question_choice_and_application_phase() {
        use crate::workflow::{Choice, HumanWait};
        let wait = HumanWait::new(
            "Select a source".into(),
            None,
            ["A", "B"]
                .map(|label| Choice {
                    label: label.into(),
                    description: None,
                })
                .into(),
            "2026-12-01T00:00:00Z".parse().unwrap(),
            "2026-12-01T00:05:00Z".parse().unwrap(),
        )
        .unwrap();
        let mut review: ChangeReview = serde_json::from_value(json!({
            "request":{"schedule":"audit","operation":"answer","values":{"wait":wait.id,"choice":"A"}},
            "wait":wait,"confirm":"b".repeat(64),"digest":"a".repeat(64),"current":"","defaults":{},
            "history":[],"notices":[],"applied":false,
            "runtime":{"state":"waiting","attempts":1,
                "usage":{"tasks":0,"requests":0,"tokens":0,"cost_nano_usd":0,
                         "incomplete":false,"recent_tasks":[]}}
        })).unwrap();
        let answer = review.request.clone();
        assert!(review.matches_wait_reply(&answer));
        let mut other = answer.clone();
        other.values.insert("choice".into(), "B".into());
        assert!(review.matches_wait(&other));
        assert!(!review.matches_wait_reply(&other));
        other.operation = Change::CancelWait;
        assert!(!review.matches_wait(&other));
        other.values.remove("choice");
        assert!(review.matches_wait(&other));
        assert!(!review.matches_wait_reply(&other));
        other.values.insert("wait".into(), "stale".into());
        assert!(!review.matches_wait(&other));
        let mut apply = answer.clone();
        apply.confirm = review.confirm.take();
        assert!(!review.matches_wait_reply(&answer));
        assert!(!review.matches_wait_reply(&apply));
        review.applied = true;
        assert!(!review.matches_wait_reply(&apply));
        review.wait = None;
        assert!(review.matches_wait_reply(&apply));
        assert!(!review.matches_wait_reply(&answer));
        review.request.confirm = apply.confirm.clone();
        assert!(!review.matches_wait_reply(&apply));
    }

    #[test]
    fn owner_review_shows_contract_and_missing_grants_independently() {
        let mut payload = json!({
            "request":{"schedule":"audit","operation":"view"},
            "digest":"revision","current":"","defaults":{},"history":[],"notices":[],"applied":false,
            "runtime":{
                "state":"paused","attempts":0,
                "usage":{"tasks":0,"requests":0,"tokens":0,"cost_nano_usd":0,
                         "incomplete":false,"recent_tasks":[]},
                "readiness":{"parent":"saved","default_route":"configured",
                             "issues":[{"code":"spawn_grant","agent":"reader"}],"truncated":false}
            }
        });
        let legacy: ChangeReview = serde_json::from_value(payload.clone()).unwrap();
        assert!(!legacy.details().join("\n").contains("ABI"));
        assert!(
            serde_json::to_value(&legacy)
                .unwrap()
                .get("execution")
                .is_none()
        );
        payload["execution"] = json!({"abi":4,"strategy":"wasm"});
        let review: ChangeReview = serde_json::from_value(payload).unwrap();
        assert_eq!(review.runtime.summary(), legacy.runtime.summary());
        for lines in [review.lines(), review.details()] {
            let text = lines.join("\n");
            assert_eq!(text.matches("ABI 4").count(), 1);
            assert!(text.contains("16 KiB"));
            assert!(text.contains("collaboration.spawn grant for reader"));
        }
        let mut view = review;
        view.runtime.readiness = None;
        assert!(view.details().join("\n").contains("ABI 4"));
    }
}
