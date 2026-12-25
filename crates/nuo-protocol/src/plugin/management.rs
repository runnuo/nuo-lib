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
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowChange {
    pub schedule: String,
    pub operation: Change,
    #[serde(default)]
    pub values: Values,
    pub confirm: Option<String>,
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
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!(
            "{} · {}",
            self.request.schedule,
            self.runtime.summary()
        )];
        lines.extend(self.runtime.details());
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
