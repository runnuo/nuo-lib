//! Owner-only workflow history retrieval, cross-cycle diff, and permission-filtered export.

use super::{
    management::RunSummary,
    report::{EvidenceStatus, WorkflowReportDiff},
};
use serde::{Deserialize, Serialize};

/// Supported permission-filtered export formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    Markdown,
    Json,
}

/// Local owner query over hot + archived workflow history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
pub enum HistoryOperation {
    /// Search retained hot and cold history with optional filters.
    Search {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        key: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<EvidenceStatus>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_cycle: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_cycle: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        limit: Option<usize>,
    },
    /// Compare two retained cycles (defaults to the two newest structured runs).
    Diff {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_cycle: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_cycle: Option<u64>,
    },
    /// Generate a permission-filtered export containing only validated public evidence.
    Export {
        format: ExportFormat,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cycle: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_cycle: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to_cycle: Option<u64>,
        /// When true, include only `verified` public conclusions and omit diagnostics.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        verified_only: bool,
    },
}

/// Request payload for `ControlRequest::QueryWorkflowHistory`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HistoryQuery {
    pub schedule: String,
    pub operation: HistoryOperation,
}

fn is_zero(v: &usize) -> bool {
    *v == 0
}

/// Explicit hot/cold history retention accounting for a workflow schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryRetention {
    pub hot_limit: usize,
    pub archive_limit: usize,
    pub hot_count: usize,
    pub archived_count: usize,
    /// Number of damaged cold-archive entries skipped during inspection so
    /// cold corruption never blocks live workflow management.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub corrupt_archived_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oldest_cycle: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub newest_cycle: Option<u64>,
}

impl HistoryRetention {
    #[must_use]
    pub fn total_retained(&self) -> usize {
        self.hot_count.saturating_add(self.archived_count)
    }

    #[must_use]
    pub fn summary(&self) -> String {
        let range = match (self.oldest_cycle, self.newest_cycle) {
            (Some(lo), Some(hi)) if lo == hi => format!(" · cycle {lo}"),
            (Some(lo), Some(hi)) => format!(" · cycles {lo}..={hi}"),
            _ => String::new(),
        };
        let damaged = if self.corrupt_archived_count > 0 {
            format!(
                " · {} damaged archived skipped",
                self.corrupt_archived_count
            )
        } else {
            String::new()
        };
        format!(
            "History retention · {} hot (max {}) · {} archived (max {}){damaged}{range}",
            self.hot_count, self.hot_limit, self.archived_count, self.archive_limit
        )
    }
}

/// Permission-filtered, shareable export document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkflowExport {
    pub format: ExportFormat,
    pub content: String,
    pub cycles: Vec<u64>,
    /// True when the requested range matched more runs than the per-export bound.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub truncated: bool,
    pub redacted: Vec<String>,
}

/// Response payload returned by `ControlRequest::QueryWorkflowHistory`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryResponse {
    pub schedule: String,
    pub retention: HistoryRetention,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runs: Vec<RunSummary>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diff: Option<WorkflowReportDiff>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub export: Option<WorkflowExport>,
}

impl HistoryResponse {
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut lines = vec![format!("{} · {}", self.schedule, self.retention.summary())];
        if let Some(diff) = &self.diff {
            lines.extend(diff.lines());
        }
        for run in &self.runs {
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
            } else if let Some(detail) = &run.report {
                lines.extend(
                    detail
                        .lines()
                        .map(|line| format!("Report | {}", line.replace(char::is_control, " "))),
                );
            }
            if run.truncated {
                lines.push("Report truncated".into());
            }
        }
        if let Some(export) = &self.export {
            let suffix = if export.truncated {
                " · truncated"
            } else {
                ""
            };
            lines.push(format!(
                "Export ({:?}) · {} cycles{suffix} · redacted: {}",
                export.format,
                export.cycles.len(),
                export.redacted.join(", ")
            ));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_query_round_trips_and_rejects_unknown_fields() {
        let query = HistoryQuery {
            schedule: "survey".into(),
            operation: HistoryOperation::Search {
                key: Some("version".into()),
                status: Some(EvidenceStatus::Conflict),
                from_cycle: Some(1),
                to_cycle: Some(25),
                limit: Some(15),
            },
        };
        let encoded = serde_json::to_string(&query).unwrap();
        let decoded: HistoryQuery = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, query);

        let bad = serde_json::json!({
            "schedule": "survey",
            "operation": { "action": "diff", "extra": true }
        });
        assert!(serde_json::from_value::<HistoryQuery>(bad).is_err());
    }

    #[test]
    fn retention_summary_reports_hot_archived_and_damaged_bounds() {
        let mut r = HistoryRetention {
            hot_limit: 10,
            archive_limit: 200,
            hot_count: 10,
            archived_count: 14,
            corrupt_archived_count: 0,
            oldest_cycle: Some(1),
            newest_cycle: Some(24),
        };
        assert_eq!(r.total_retained(), 24);
        assert_eq!(
            r.summary(),
            "History retention · 10 hot (max 10) · 14 archived (max 200) · cycles 1..=24"
        );
        let wire = serde_json::to_string(&r).unwrap();
        assert!(!wire.contains("corrupt_archived_count"));

        r.corrupt_archived_count = 2;
        assert_eq!(
            r.summary(),
            "History retention · 10 hot (max 10) · 14 archived (max 200) · 2 damaged archived skipped · cycles 1..=24"
        );
    }

    #[test]
    fn export_query_and_payload_preserve_verified_only_and_truncated_flags() {
        let query = HistoryQuery {
            schedule: "survey".into(),
            operation: HistoryOperation::Export {
                format: ExportFormat::Markdown,
                cycle: None,
                from_cycle: Some(1),
                to_cycle: Some(80),
                verified_only: true,
            },
        };
        let decoded: HistoryQuery =
            serde_json::from_str(&serde_json::to_string(&query).unwrap()).unwrap();
        assert_eq!(decoded, query);

        let export = WorkflowExport {
            format: ExportFormat::Json,
            content: "{}".into(),
            cycles: vec![31, 80],
            truncated: true,
            redacted: vec!["owner_only_entries".into(), "unverified_entries".into()],
        };
        let resp = HistoryResponse {
            schedule: "survey".into(),
            retention: HistoryRetention {
                hot_limit: 10,
                archive_limit: 200,
                hot_count: 10,
                archived_count: 70,
                corrupt_archived_count: 0,
                oldest_cycle: Some(1),
                newest_cycle: Some(80),
            },
            runs: vec![],
            diff: None,
            export: Some(export),
        };
        assert!(resp.lines().iter().any(|l| l.contains("truncated")));
    }
}
