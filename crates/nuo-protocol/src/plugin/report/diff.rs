//! Deterministic cross-cycle diff classification for [`WorkflowReport`].

use super::{Conclusion, EvidenceRecord, EvidenceStatus, WorkflowReport};
use nuo_ui_view::UiTone;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Classification of one change between two workflow cycles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffKind {
    Added,
    Changed,
    Removed,
    StatusChanged,
}

impl DiffKind {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Added => "added",
            Self::Changed => "changed",
            Self::Removed => "removed",
            Self::StatusChanged => "status changed",
        }
    }

    #[must_use]
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Added => "+",
            Self::Changed => "~",
            Self::Removed => "-",
            Self::StatusChanged => "!",
        }
    }

    #[must_use]
    pub fn tone(self) -> UiTone {
        match self {
            Self::Added => UiTone::Success,
            Self::Changed => UiTone::Accent,
            Self::Removed => UiTone::Danger,
            Self::StatusChanged => UiTone::Warning,
        }
    }
}

/// One fact/conclusion delta between two cycles.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConclusionDiff {
    pub key: String,
    pub kind: DiffKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_status: Option<EvidenceStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_status: Option<EvidenceStatus>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before_evidence_cycle: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub after_evidence_cycle: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub evidence: Vec<EvidenceRecord>,
}

/// Deterministic comparison between two cycles of one workflow schedule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowReportDiff {
    pub from_cycle: u64,
    pub to_cycle: u64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub entries: Vec<ConclusionDiff>,
    #[serde(default)]
    pub unchanged: usize,
}

impl WorkflowReport {
    /// Compare two structured reports (`older` -> `newer`) and classify every
    /// added, changed, removed, or status-transitioned conclusion.
    #[must_use]
    pub fn diff(older: &Self, newer: &Self) -> WorkflowReportDiff {
        let before_map: BTreeMap<&str, &Conclusion> = older
            .conclusions
            .iter()
            .map(|c| (c.key.as_str(), c))
            .collect();
        let after_map: BTreeMap<&str, &Conclusion> = newer
            .conclusions
            .iter()
            .map(|c| (c.key.as_str(), c))
            .collect();
        let keys: BTreeSet<&str> = before_map.keys().chain(after_map.keys()).copied().collect();
        let mut entries = Vec::new();
        let mut unchanged = 0usize;
        for key in keys {
            match (before_map.get(key).copied(), after_map.get(key).copied()) {
                (None, Some(after)) => {
                    let kind = if after.status == EvidenceStatus::Missing {
                        DiffKind::Removed
                    } else {
                        DiffKind::Added
                    };
                    entries.push(ConclusionDiff {
                        key: key.to_owned(),
                        kind,
                        before_status: None,
                        after_status: Some(after.status),
                        before_value: None,
                        after_value: after.value.clone(),
                        before_evidence_cycle: None,
                        after_evidence_cycle: Some(after.evidence_cycle),
                        reason: after.reason.clone(),
                        evidence: after.evidence.clone(),
                    });
                }
                (Some(before), None) => {
                    if before.status == EvidenceStatus::Missing {
                        unchanged += 1;
                    } else {
                        entries.push(ConclusionDiff {
                            key: key.to_owned(),
                            kind: DiffKind::Removed,
                            before_status: Some(before.status),
                            after_status: None,
                            before_value: before.value.clone(),
                            after_value: None,
                            before_evidence_cycle: Some(before.evidence_cycle),
                            after_evidence_cycle: None,
                            reason: Some("removed".into()),
                            evidence: before.evidence.clone(),
                        });
                    }
                }
                (Some(before), Some(after)) => {
                    if before.status != after.status {
                        let kind = if matches!(
                            before.status,
                            EvidenceStatus::Verified | EvidenceStatus::Reported
                        ) && after.status == EvidenceStatus::Missing
                        {
                            DiffKind::Removed
                        } else {
                            DiffKind::StatusChanged
                        };
                        entries.push(ConclusionDiff {
                            key: key.to_owned(),
                            kind,
                            before_status: Some(before.status),
                            after_status: Some(after.status),
                            before_value: before.value.clone(),
                            after_value: after.value.clone(),
                            before_evidence_cycle: Some(before.evidence_cycle),
                            after_evidence_cycle: Some(after.evidence_cycle),
                            reason: after.reason.clone(),
                            evidence: if after.evidence.is_empty() {
                                before.evidence.clone()
                            } else {
                                after.evidence.clone()
                            },
                        });
                    } else if before.value != after.value {
                        entries.push(ConclusionDiff {
                            key: key.to_owned(),
                            kind: DiffKind::Changed,
                            before_status: Some(before.status),
                            after_status: Some(after.status),
                            before_value: before.value.clone(),
                            after_value: after.value.clone(),
                            before_evidence_cycle: Some(before.evidence_cycle),
                            after_evidence_cycle: Some(after.evidence_cycle),
                            reason: after.reason.clone(),
                            evidence: after.evidence.clone(),
                        });
                    } else {
                        unchanged += 1;
                    }
                }
                (None, None) => {}
            }
        }
        WorkflowReportDiff {
            from_cycle: older.cycle,
            to_cycle: newer.cycle,
            entries,
            unchanged,
        }
    }
}

impl WorkflowReportDiff {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Filter out `owner_only` evidence records before sharing or exporting a diff.
    #[must_use]
    pub fn sanitized_for_export(&self) -> Self {
        Self {
            from_cycle: self.from_cycle,
            to_cycle: self.to_cycle,
            unchanged: self.unchanged,
            entries: self
                .entries
                .iter()
                .map(|entry| {
                    let mut cloned = entry.clone();
                    cloned.evidence.retain(|ev| !ev.owner_only);
                    cloned
                })
                .collect(),
        }
    }
}
