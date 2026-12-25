//! Structured, bounded workflow report contract shared by Server, CLI, and Desktop.
//!
//! Workflows may emit a [`WorkflowReport`] alongside their plain-text report so
//! users can trace every conclusion to its cycle, source, publisher, verbatim
//! quote, read receipt, and observation timestamp while keeping plain-text and
//! legacy reports readable.

use crate::plugin::runtime::WorkflowOutcome;
use jiff::Timestamp;
use nuo_ui_view::{UiIntent, UiKeyValue, UiListItem, UiNode, UiTone, UiView};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

pub const WORKFLOW_REPORT_VERSION: u32 = 1;
pub const MAX_WORKFLOW_REPORT_BYTES: usize = 24 * 1024;
const MAX_CONCLUSIONS: usize = 16;
const MAX_EVIDENCE_PER_CONCLUSION: usize = 16;
const MAX_DIAGNOSTICS: usize = 32;

/// Semantic verification status of a conclusion or diagnostic entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EvidenceStatus {
    Verified,
    Conflict,
    Expired,
    Truncated,
    Unverified,
    Missing,
}

impl EvidenceStatus {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Verified => "verified",
            Self::Conflict => "conflict",
            Self::Expired => "expired",
            Self::Truncated => "truncated",
            Self::Unverified => "unverified",
            Self::Missing => "missing",
        }
    }

    #[must_use]
    pub fn tone(self) -> UiTone {
        match self {
            Self::Verified => UiTone::Success,
            Self::Conflict | Self::Truncated => UiTone::Danger,
            Self::Expired | Self::Unverified => UiTone::Warning,
            Self::Missing => UiTone::Muted,
        }
    }
}

/// Host-observed read receipt classification on an evidence item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptStatus {
    Confirmed,
    NotCalled,
    Truncated,
    InvalidArticle,
    InvalidSequence,
    Missing,
}

impl ReceiptStatus {
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Confirmed => "confirmed",
            Self::NotCalled => "not called",
            Self::Truncated => "truncated",
            Self::InvalidArticle => "invalid article",
            Self::InvalidSequence => "invalid sequence",
            Self::Missing => "missing",
        }
    }
}

/// One traceable source observation backing a conclusion or explaining rejection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

/// One conclusion (verified, conflicted, expired, truncated, unverified, or missing).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

/// Source-level or cycle-level diagnostic entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
}

/// Bounded, self-contained structured report persisted per cycle by the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkflowReport {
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

fn valid_short_token(value: &str, max_bytes: usize) -> bool {
    !value.is_empty()
        && value.len() <= max_bytes
        && value.trim() == value
        && !value.chars().any(char::is_control)
}

fn valid_text(value: &str, max_bytes: usize, allow_newlines: bool) -> bool {
    !value.trim().is_empty()
        && value.len() <= max_bytes
        && !value
            .chars()
            .any(|c| c.is_control() && (!allow_newlines || c != '\n'))
}

fn valid_url(value: &str) -> bool {
    if value.is_empty() || value.len() > 2048 || value.chars().any(char::is_control) {
        return false;
    }
    let Ok(parsed) = url::Url::parse(value) else {
        return false;
    };
    matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some()
        && parsed.username().is_empty()
        && parsed.password().is_none()
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn format_timestamp(secs: i64) -> String {
    Timestamp::from_second(secs)
        .map(|ts| ts.to_string())
        .unwrap_or_else(|_| secs.to_string())
}

fn short_digest(digest: &str) -> &str {
    digest.get(..12).unwrap_or(digest)
}

fn sanitize_inline(value: &str) -> String {
    value.replace(char::is_control, " ")
}

fn format_evidence_line(record: &EvidenceRecord) -> String {
    let mut parts = Vec::new();
    let source = match &record.publisher {
        Some(pub_name) => format!(
            "{} ({})",
            sanitize_inline(&record.source),
            sanitize_inline(pub_name)
        ),
        None => sanitize_inline(&record.source),
    };
    parts.push(source);
    if let Some(quote) = &record.quote {
        let verified = if record.quote_verified {
            "quote verified"
        } else {
            "quote unverified"
        };
        parts.push(format!("\"{}\" [{verified}]", sanitize_inline(quote)));
    }
    let receipt = match &record.receipt_digest {
        Some(digest) => format!(
            "receipt {} ({})",
            record.receipt_status.label(),
            short_digest(digest)
        ),
        None => format!("receipt {}", record.receipt_status.label()),
    };
    parts.push(receipt);
    parts.push(format!("observed {}", format_timestamp(record.observed_at)));
    if let Some(reason) = &record.reason {
        parts.push(format!("reason {}", sanitize_inline(reason)));
    }
    parts.push(sanitize_inline(&record.url));
    parts.join(" · ")
}

fn format_diagnostic_line(diag: &ReportDiagnostic) -> String {
    let mut parts = vec![format!(
        "[{}] {}",
        diag.status.label(),
        sanitize_inline(&diag.reason)
    )];
    if let Some(key) = &diag.key {
        parts.push(format!("key {}", sanitize_inline(key)));
    }
    match (&diag.source, &diag.publisher) {
        (Some(src), Some(pub_name)) => {
            parts.push(format!(
                "{} ({})",
                sanitize_inline(src),
                sanitize_inline(pub_name)
            ));
        }
        (Some(src), None) => parts.push(sanitize_inline(src)),
        (None, Some(pub_name)) => parts.push(sanitize_inline(pub_name)),
        (None, None) => {}
    }
    if let Some(receipt) = diag.receipt_status {
        parts.push(format!("receipt {}", receipt.label()));
    }
    if let Some(ts) = diag.observed_at {
        parts.push(format!("observed {}", format_timestamp(ts)));
    }
    if let Some(url) = &diag.url {
        parts.push(sanitize_inline(url));
    }
    parts.join(" · ")
}

impl WorkflowReport {
    /// Validate bounds, identifiers, URLs, digests, and verification invariants.
    pub fn validate(&self) -> Result<(), String> {
        if self.version != WORKFLOW_REPORT_VERSION {
            return Err("unsupported structured report version".into());
        }
        if self.cycle == 0 {
            return Err("structured report requires a positive cycle".into());
        }
        if self.conclusions.len() > MAX_CONCLUSIONS || self.diagnostics.len() > MAX_DIAGNOSTICS {
            return Err("structured report exceeds entry limits".into());
        }
        if self
            .milestone
            .as_deref()
            .is_some_and(|m| !valid_short_token(m, 64))
        {
            return Err("invalid milestone identifier in structured report".into());
        }
        if self
            .summary
            .as_deref()
            .is_some_and(|s| !valid_text(s, 4096, true))
        {
            return Err("invalid summary in structured report".into());
        }
        for conclusion in &self.conclusions {
            if !valid_short_token(&conclusion.key, 64)
                || conclusion.evidence_cycle == 0
                || conclusion.evidence_cycle > self.cycle
                || conclusion.evidence.len() > MAX_EVIDENCE_PER_CONCLUSION
                || conclusion
                    .value
                    .as_deref()
                    .is_some_and(|v| !valid_text(v, 512, false))
                || conclusion
                    .reason
                    .as_deref()
                    .is_some_and(|r| !valid_short_token(r, 64))
            {
                return Err("invalid conclusion in structured report".into());
            }
            if conclusion.status == EvidenceStatus::Verified
                && (conclusion.value.is_none()
                    || conclusion.evidence.is_empty()
                    || conclusion.evidence.iter().any(|e| {
                        e.receipt_status != ReceiptStatus::Confirmed || e.receipt_digest.is_none()
                    }))
            {
                return Err("verified conclusion requires confirmed evidence receipts".into());
            }
            for item in &conclusion.evidence {
                if !valid_short_token(&item.source, 64)
                    || item
                        .publisher
                        .as_deref()
                        .is_some_and(|p| !valid_short_token(p, 64))
                    || !valid_url(&item.url)
                    || item
                        .quote
                        .as_deref()
                        .is_some_and(|q| !valid_text(q, 512, false))
                    || item
                        .receipt_digest
                        .as_deref()
                        .is_some_and(|d| !valid_digest(d))
                    || item
                        .reason
                        .as_deref()
                        .is_some_and(|r| !valid_short_token(r, 64))
                    || (item.quote_verified
                        && (item.quote.is_none()
                            || item.receipt_status != ReceiptStatus::Confirmed))
                {
                    return Err("invalid evidence record in structured report".into());
                }
            }
        }
        for diag in &self.diagnostics {
            if !valid_short_token(&diag.reason, 64)
                || diag
                    .key
                    .as_deref()
                    .is_some_and(|k| !valid_short_token(k, 64))
                || diag
                    .source
                    .as_deref()
                    .is_some_and(|s| !valid_short_token(s, 64))
                || diag
                    .publisher
                    .as_deref()
                    .is_some_and(|p| !valid_short_token(p, 64))
                || diag.url.as_deref().is_some_and(|u| !valid_url(u))
            {
                return Err("invalid diagnostic in structured report".into());
            }
        }
        let encoded = serde_json::to_vec(self).map_err(|e| e.to_string())?;
        if encoded.len() > MAX_WORKFLOW_REPORT_BYTES {
            return Err("structured report exceeds byte limit".into());
        }
        Ok(())
    }

    /// Deterministic plain-text lines shared by CLI and management projections.
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut out = Vec::new();
        let mut header = format!(
            "Cycle {} · {}",
            self.cycle,
            if self.review_required {
                "review required"
            } else {
                "verified"
            }
        );
        if self.deferred {
            header.push_str(" · deferred");
        }
        if let Some(milestone) = &self.milestone {
            header.push_str(&format!(" · milestone {}", sanitize_inline(milestone)));
        }
        out.push(header);
        if let Some(summary) = &self.summary {
            for line in summary.lines() {
                out.push(format!("Summary | {}", sanitize_inline(line)));
            }
        }
        for conclusion in &self.conclusions {
            let mut head = format!(
                "[{}] {}",
                conclusion.status.label(),
                sanitize_inline(&conclusion.key)
            );
            if let Some(value) = &conclusion.value {
                head.push_str(&format!(" = {}", sanitize_inline(value)));
            }
            head.push_str(&format!(" (cycle {})", conclusion.evidence_cycle));
            if conclusion.changed {
                head.push_str(" · changed");
            }
            if let Some(reason) = &conclusion.reason {
                head.push_str(&format!(" · {}", sanitize_inline(reason)));
            }
            out.push(head);
            for record in &conclusion.evidence {
                out.push(format!("  - {}", format_evidence_line(record)));
            }
        }
        for diag in &self.diagnostics {
            out.push(format!("Diagnostic | {}", format_diagnostic_line(diag)));
        }
        out
    }

    /// Full plain-text rendering including schedule/outcome header when available.
    #[must_use]
    pub fn render_text(
        &self,
        schedule: &str,
        finished: Option<Timestamp>,
        outcome: Option<WorkflowOutcome>,
    ) -> String {
        let mut lines = Vec::new();
        let mut top = sanitize_inline(schedule);
        if let Some(outcome) = outcome {
            top.push_str(&format!(" · {outcome:?}").to_lowercase());
        }
        if let Some(ts) = finished {
            top.push_str(&format!(" · finished {ts}"));
        }
        lines.push(top);
        lines.extend(self.lines());
        lines.join("\n")
    }

    /// Build a bounded declarative [`UiView`] rendered identically by Desktop and CLI.
    #[must_use]
    pub fn to_ui_view(
        &self,
        schedule: &str,
        finished: Option<Timestamp>,
        outcome: Option<WorkflowOutcome>,
    ) -> UiView {
        let mut children = Vec::new();
        let mut badges = vec![UiNode::badge(
            "status",
            if self.review_required {
                "review required"
            } else {
                "verified"
            },
            if self.review_required {
                UiTone::Warning
            } else {
                UiTone::Success
            },
        )];
        if self.deferred {
            badges.push(UiNode::badge("deferred", "deferred", UiTone::Muted));
        }
        children.push(UiNode::row("badges", badges));

        let mut meta = vec![
            UiKeyValue::new("Schedule", sanitize_inline(schedule)),
            UiKeyValue::new("Cycle", self.cycle.to_string()).mono(),
        ];
        if let Some(outcome) = outcome {
            meta.push(UiKeyValue::new(
                "Outcome",
                format!("{outcome:?}").to_lowercase(),
            ));
        }
        if let Some(ts) = finished {
            meta.push(UiKeyValue::new("Finished", ts.to_string()).mono());
        }
        if let Some(milestone) = &self.milestone {
            meta.push(UiKeyValue::new("Milestone", sanitize_inline(milestone)).mono());
        }
        children.push(UiNode::key_value("meta", meta));

        if let Some(summary) = &self.summary {
            children.push(UiNode::Section {
                id: "summary".into(),
                title: "Summary".into(),
                subtitle: None,
                collapsible: false,
                default_open: true,
                children: vec![UiNode::text("summary-text", summary.clone())],
            });
        }

        if !self.conclusions.is_empty() {
            let mut conclusion_nodes = Vec::new();
            for (idx, conclusion) in self.conclusions.iter().enumerate() {
                let mut sub = Vec::new();
                let mut row = vec![UiNode::badge(
                    format!("c-{idx}-badge"),
                    conclusion.status.label(),
                    conclusion.status.tone(),
                )];
                if conclusion.changed {
                    row.push(UiNode::badge(
                        format!("c-{idx}-changed"),
                        "changed",
                        UiTone::Accent,
                    ));
                }
                if let Some(reason) = &conclusion.reason {
                    row.push(UiNode::badge(
                        format!("c-{idx}-reason"),
                        sanitize_inline(reason),
                        UiTone::Muted,
                    ));
                }
                sub.push(UiNode::row(format!("c-{idx}-badges"), row));

                let mut kv = vec![
                    UiKeyValue::new("Evidence cycle", conclusion.evidence_cycle.to_string()).mono(),
                ];
                if let Some(value) = &conclusion.value {
                    kv.push(UiKeyValue::new("Conclusion", sanitize_inline(value)));
                }
                sub.push(UiNode::key_value(format!("c-{idx}-kv"), kv));

                if !conclusion.evidence.is_empty() {
                    let items = conclusion
                        .evidence
                        .iter()
                        .map(|record| {
                            let label = match &record.publisher {
                                Some(pub_name) => format!(
                                    "{} ({})",
                                    sanitize_inline(&record.source),
                                    sanitize_inline(pub_name)
                                ),
                                None => sanitize_inline(&record.source),
                            };
                            let mut detail_parts = Vec::new();
                            if let Some(quote) = &record.quote {
                                let verified = if record.quote_verified {
                                    "verified quote"
                                } else {
                                    "unverified quote"
                                };
                                detail_parts
                                    .push(format!("\"{}\" ({verified})", sanitize_inline(quote)));
                            }
                            let receipt = match &record.receipt_digest {
                                Some(digest) => format!(
                                    "receipt {} · {}",
                                    record.receipt_status.label(),
                                    short_digest(digest)
                                ),
                                None => format!("receipt {}", record.receipt_status.label()),
                            };
                            detail_parts.push(receipt);
                            detail_parts
                                .push(format!("observed {}", format_timestamp(record.observed_at)));
                            if let Some(reason) = &record.reason {
                                detail_parts.push(format!("reason {}", sanitize_inline(reason)));
                            }
                            detail_parts.push(sanitize_inline(&record.url));
                            let tone = match record.receipt_status {
                                ReceiptStatus::Confirmed if record.quote_verified => {
                                    UiTone::Success
                                }
                                ReceiptStatus::Truncated => UiTone::Danger,
                                ReceiptStatus::Confirmed => UiTone::Warning,
                                _ => UiTone::Muted,
                            };
                            UiListItem::new(label)
                                .with_detail(detail_parts.join(" · "))
                                .with_badge(record.receipt_status.label())
                                .with_tone(tone)
                                .with_intent(UiIntent::OpenUrl {
                                    url: record.url.clone(),
                                })
                        })
                        .collect();
                    sub.push(UiNode::list(format!("c-{idx}-evidence"), items));
                }

                let title = match &conclusion.value {
                    Some(v) => format!(
                        "{} = {}",
                        sanitize_inline(&conclusion.key),
                        sanitize_inline(v)
                    ),
                    None => sanitize_inline(&conclusion.key),
                };
                conclusion_nodes.push(UiNode::Section {
                    id: format!("conclusion-{idx}"),
                    title,
                    subtitle: Some(format!(
                        "{} · cycle {}",
                        conclusion.status.label(),
                        conclusion.evidence_cycle
                    )),
                    collapsible: false,
                    default_open: true,
                    children: sub,
                });
            }
            children.push(UiNode::Section {
                id: "conclusions".into(),
                title: "Conclusions & evidence".into(),
                subtitle: None,
                collapsible: false,
                default_open: true,
                children: conclusion_nodes,
            });
        }

        if !self.diagnostics.is_empty() {
            let items = self
                .diagnostics
                .iter()
                .map(|diag| {
                    let mut detail_parts = Vec::new();
                    if let Some(key) = &diag.key {
                        detail_parts.push(format!("key {}", sanitize_inline(key)));
                    }
                    match (&diag.source, &diag.publisher) {
                        (Some(src), Some(pub_name)) => detail_parts.push(format!(
                            "{} ({})",
                            sanitize_inline(src),
                            sanitize_inline(pub_name)
                        )),
                        (Some(src), None) => detail_parts.push(sanitize_inline(src)),
                        (None, Some(pub_name)) => detail_parts.push(sanitize_inline(pub_name)),
                        (None, None) => {}
                    }
                    if let Some(receipt) = diag.receipt_status {
                        detail_parts.push(format!("receipt {}", receipt.label()));
                    }
                    if let Some(ts) = diag.observed_at {
                        detail_parts.push(format!("observed {}", format_timestamp(ts)));
                    }
                    if let Some(url) = &diag.url {
                        detail_parts.push(sanitize_inline(url));
                    }
                    let mut item = UiListItem::new(sanitize_inline(&diag.reason))
                        .with_badge(diag.status.label())
                        .with_tone(diag.status.tone());
                    if !detail_parts.is_empty() {
                        item = item.with_detail(detail_parts.join(" · "));
                    }
                    if let Some(url) = &diag.url {
                        item = item.with_intent(UiIntent::OpenUrl { url: url.clone() });
                    }
                    item
                })
                .collect();
            children.push(UiNode::Section {
                id: "diagnostics".into(),
                title: "Diagnostics".into(),
                subtitle: None,
                collapsible: false,
                default_open: true,
                children: vec![UiNode::list("diagnostics-list", items)],
            });
        }

        let summary_line = format!(
            "Cycle {} · {} · {} conclusions",
            self.cycle,
            if self.review_required {
                "review required"
            } else {
                "verified"
            },
            self.conclusions.len()
        );
        let fallback = self.render_text(schedule, finished, outcome);
        UiView::new(UiNode::column("workflow-report", children), fallback)
            .with_summary(summary_line)
            .with_default_expanded(true)
            .with_failed(
                self.review_required || outcome.is_some_and(|o| o != WorkflowOutcome::Succeeded),
            )
            .into_bounded()
    }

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
                        let kind = if before.status == EvidenceStatus::Verified
                            && after.status == EvidenceStatus::Missing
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

    /// Filter out unapproved discovery nominations before sharing or exporting.
    #[must_use]
    pub fn sanitized_for_export(&self) -> Self {
        let is_private_nomination =
            |reason: Option<&str>| matches!(reason, Some("owner_review_required"));
        let conclusions = self
            .conclusions
            .iter()
            .map(|c| {
                let mut cloned = c.clone();
                cloned
                    .evidence
                    .retain(|ev| !is_private_nomination(ev.reason.as_deref()));
                cloned
            })
            .collect();
        let diagnostics = self
            .diagnostics
            .iter()
            .filter(|d| !is_private_nomination(Some(d.reason.as_str())))
            .cloned()
            .collect();
        Self {
            version: self.version,
            cycle: self.cycle,
            deferred: self.deferred,
            review_required: self.review_required,
            milestone: self.milestone.clone(),
            summary: self.summary.clone(),
            conclusions,
            diagnostics,
        }
    }

    /// Render a clean, shareable Markdown section for this structured report.
    #[must_use]
    pub fn to_markdown(
        &self,
        schedule: &str,
        finished: Option<Timestamp>,
        outcome: Option<WorkflowOutcome>,
    ) -> String {
        let mut out = String::new();
        out.push_str(&format!(
            "## {} — Cycle {}\n\n",
            sanitize_inline(schedule),
            self.cycle
        ));
        out.push_str(&format!(
            "- **Status**: {}{}\n",
            if self.review_required {
                "review required"
            } else {
                "verified"
            },
            if self.deferred { " (deferred)" } else { "" }
        ));
        if let Some(outcome) = outcome {
            out.push_str(&format!(
                "- **Outcome**: {}\n",
                format!("{outcome:?}").to_lowercase()
            ));
        }
        if let Some(ts) = finished {
            out.push_str(&format!("- **Finished**: `{ts}`\n"));
        }
        if let Some(milestone) = &self.milestone {
            out.push_str(&format!(
                "- **Milestone**: `{}`\n",
                sanitize_inline(milestone)
            ));
        }
        if let Some(summary) = &self.summary {
            out.push_str("\n### Summary\n\n");
            out.push_str(&summary.replace('\r', ""));
            out.push('\n');
        }
        if !self.conclusions.is_empty() {
            out.push_str("\n### Conclusions & Evidence\n\n");
            for conclusion in &self.conclusions {
                let value = conclusion
                    .value
                    .as_deref()
                    .map(|v| format!(" = `{}`", sanitize_inline(v)))
                    .unwrap_or_default();
                let changed = if conclusion.changed {
                    " · changed"
                } else {
                    ""
                };
                let reason = conclusion
                    .reason
                    .as_deref()
                    .map(|r| format!(" · `{}`", sanitize_inline(r)))
                    .unwrap_or_default();
                out.push_str(&format!(
                    "- **[{}]** `{}`{} (evidence cycle {}{}{})\n",
                    conclusion.status.label(),
                    sanitize_inline(&conclusion.key),
                    value,
                    conclusion.evidence_cycle,
                    changed,
                    reason
                ));
                for record in &conclusion.evidence {
                    out.push_str(&format!("  - {}\n", format_evidence_line(record)));
                }
            }
        }
        if !self.diagnostics.is_empty() {
            out.push_str("\n### Diagnostics\n\n");
            for diag in &self.diagnostics {
                out.push_str(&format!("- {}\n", format_diagnostic_line(diag)));
            }
        }
        out
    }
}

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

fn format_diff_entry(entry: &ConclusionDiff) -> String {
    let key = sanitize_inline(&entry.key);
    let body = match entry.kind {
        DiffKind::Added => {
            let status = entry.after_status.map_or("unknown", EvidenceStatus::label);
            match &entry.after_value {
                Some(v) => format!("{key} = {} ({status})", sanitize_inline(v)),
                None => format!("{key} ({status})"),
            }
        }
        DiffKind::Removed => {
            let before = entry
                .before_value
                .as_deref()
                .map(|v| format!(" (was {})", sanitize_inline(v)))
                .unwrap_or_default();
            format!("{key}{before}")
        }
        DiffKind::Changed => format!(
            "{key}: {} -> {}",
            entry
                .before_value
                .as_deref()
                .map_or("(none)".into(), sanitize_inline),
            entry
                .after_value
                .as_deref()
                .map_or("(none)".into(), sanitize_inline),
        ),
        DiffKind::StatusChanged => {
            let before = entry.before_status.map_or("none", EvidenceStatus::label);
            let after = entry.after_status.map_or("none", EvidenceStatus::label);
            let val = match (&entry.before_value, &entry.after_value) {
                (Some(a), Some(b)) if a != b => {
                    format!(" · {} -> {}", sanitize_inline(a), sanitize_inline(b))
                }
                (_, Some(b)) => format!(" · {}", sanitize_inline(b)),
                (Some(a), None) => format!(" · was {}", sanitize_inline(a)),
                (None, None) => String::new(),
            };
            format!("{key}: {before} -> {after}{val}")
        }
    };
    let mut line = format!("{} [{}] {body}", entry.kind.symbol(), entry.kind.label());
    if let Some(reason) = &entry.reason {
        line.push_str(&format!(" · {}", sanitize_inline(reason)));
    }
    line
}

impl WorkflowReportDiff {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Filter unapproved nomination evidence before exporting a diff.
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
                    cloned
                        .evidence
                        .retain(|ev| ev.reason.as_deref() != Some("owner_review_required"));
                    cloned
                })
                .collect(),
        }
    }

    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![format!(
            "Changes cycle {} -> {} · {} changes · {} unchanged",
            self.from_cycle,
            self.to_cycle,
            self.entries.len(),
            self.unchanged
        )];
        if self.entries.is_empty() {
            out.push("No conclusion changes between selected cycles.".into());
            return out;
        }
        for entry in &self.entries {
            out.push(format_diff_entry(entry));
            for record in &entry.evidence {
                out.push(format!("  - {}", format_evidence_line(record)));
            }
        }
        out
    }

    #[must_use]
    pub fn to_markdown(&self, schedule: &str) -> String {
        let mut out = format!(
            "## {} — Diff Cycle {} -> {}\n\n",
            sanitize_inline(schedule),
            self.from_cycle,
            self.to_cycle
        );
        out.push_str(&format!(
            "- **Changed entries**: {}\n- **Unchanged entries**: {}\n\n",
            self.entries.len(),
            self.unchanged
        ));
        if self.entries.is_empty() {
            out.push_str("No conclusion changes between selected cycles.\n");
            return out;
        }
        for entry in &self.entries {
            out.push_str(&format!("- {}\n", format_diff_entry(entry)));
            for record in &entry.evidence {
                out.push_str(&format!("  - {}\n", format_evidence_line(record)));
            }
        }
        out
    }

    #[must_use]
    pub fn to_ui_view(&self, schedule: &str) -> UiView {
        let mut children = vec![UiNode::key_value(
            "diff-meta",
            vec![
                UiKeyValue::new("Schedule", sanitize_inline(schedule)),
                UiKeyValue::new(
                    "Cycles",
                    format!("{} -> {}", self.from_cycle, self.to_cycle),
                )
                .mono(),
                UiKeyValue::new("Changes", self.entries.len().to_string()).mono(),
                UiKeyValue::new("Unchanged", self.unchanged.to_string()).mono(),
            ],
        )];
        if self.entries.is_empty() {
            children.push(UiNode::text(
                "diff-empty",
                "No conclusion changes between selected cycles.",
            ));
        } else {
            let mut items = Vec::new();
            for (idx, entry) in self.entries.iter().enumerate() {
                let mut sub = vec![UiNode::row(
                    format!("d-{idx}-badges"),
                    vec![UiNode::badge(
                        format!("d-{idx}-kind"),
                        entry.kind.label(),
                        entry.kind.tone(),
                    )],
                )];
                sub.push(UiNode::text(
                    format!("d-{idx}-summary"),
                    format_diff_entry(entry),
                ));
                if !entry.evidence.is_empty() {
                    let ev_items = entry
                        .evidence
                        .iter()
                        .map(|record| {
                            let label = match &record.publisher {
                                Some(pub_name) => format!(
                                    "{} ({})",
                                    sanitize_inline(&record.source),
                                    sanitize_inline(pub_name)
                                ),
                                None => sanitize_inline(&record.source),
                            };
                            UiListItem::new(label)
                                .with_detail(format_evidence_line(record))
                                .with_badge(record.receipt_status.label())
                                .with_intent(UiIntent::OpenUrl {
                                    url: record.url.clone(),
                                })
                        })
                        .collect();
                    sub.push(UiNode::list(format!("d-{idx}-evidence"), ev_items));
                }
                items.push(UiNode::Section {
                    id: format!("diff-entry-{idx}"),
                    title: sanitize_inline(&entry.key),
                    subtitle: Some(entry.kind.label().into()),
                    collapsible: false,
                    default_open: true,
                    children: sub,
                });
            }
            children.push(UiNode::Section {
                id: "diff-entries".into(),
                title: format!("Changes ({} -> {})", self.from_cycle, self.to_cycle),
                subtitle: None,
                collapsible: false,
                default_open: true,
                children: items,
            });
        }
        let summary = format!(
            "Diff cycle {} -> {} · {} changes",
            self.from_cycle,
            self.to_cycle,
            self.entries.len()
        );
        let fallback = format!("{}\n{}", sanitize_inline(schedule), self.lines().join("\n"));
        UiView::new(UiNode::column("workflow-diff", children), fallback)
            .with_summary(summary)
            .with_default_expanded(true)
            .into_bounded()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn confirmed_evidence(source: &str, publisher: &str, url: &str, quote: &str) -> EvidenceRecord {
        EvidenceRecord {
            source: source.into(),
            publisher: Some(publisher.into()),
            url: url.into(),
            quote: Some(quote.into()),
            quote_verified: true,
            receipt_status: ReceiptStatus::Confirmed,
            receipt_digest: Some("a".repeat(64)),
            observed_at: 1_700_000_100,
            reason: None,
        }
    }

    #[test]
    fn verified_report_validates_and_projects_consistent_ui_and_fallback() {
        let report = WorkflowReport {
            version: WORKFLOW_REPORT_VERSION,
            cycle: 2,
            deferred: false,
            review_required: false,
            milestone: Some("version".into()),
            summary: Some("Two independent publishers confirmed 1.85.0.".into()),
            conclusions: vec![Conclusion {
                key: "version".into(),
                value: Some("1.85.0".into()),
                status: EvidenceStatus::Verified,
                changed: true,
                evidence_cycle: 2,
                reason: None,
                evidence: vec![
                    confirmed_evidence(
                        "blog",
                        "rust-lang",
                        "https://blog.rust-lang.org/a",
                        "1.85.0",
                    ),
                    confirmed_evidence(
                        "index",
                        "releases-rs",
                        "https://releases.rs/docs/1.85.0/",
                        "1.85.0",
                    ),
                ],
            }],
            diagnostics: vec![],
        };
        assert!(report.validate().is_ok());
        let view = report.to_ui_view(
            "survey",
            Timestamp::from_second(1_700_000_120).ok(),
            Some(WorkflowOutcome::Succeeded),
        );
        assert!(view.is_valid());
        assert!(!view.failed);
        for expected in [
            "survey",
            "Cycle 2 · verified",
            "[verified] version = 1.85.0 (cycle 2) · changed",
            "blog (rust-lang)",
            "index (releases-rs)",
            "\"1.85.0\" [quote verified]",
            "receipt confirmed (aaaaaaaaaaaa)",
            "https://blog.rust-lang.org/a",
            "https://releases.rs/docs/1.85.0/",
        ] {
            assert!(
                view.fallback.contains(expected),
                "missing {expected} in:\n{}",
                view.fallback
            );
        }
    }

    #[test]
    fn rejects_unconfirmed_verified_conclusion_and_malformed_fields() {
        let mut report = WorkflowReport {
            version: WORKFLOW_REPORT_VERSION,
            cycle: 1,
            deferred: false,
            review_required: false,
            milestone: None,
            summary: None,
            conclusions: vec![Conclusion {
                key: "version".into(),
                value: Some("1.85.0".into()),
                status: EvidenceStatus::Verified,
                changed: true,
                evidence_cycle: 1,
                reason: None,
                evidence: vec![EvidenceRecord {
                    source: "a".into(),
                    publisher: Some("one".into()),
                    url: "https://one.example/a".into(),
                    quote: Some("1.85.0".into()),
                    quote_verified: false,
                    receipt_status: ReceiptStatus::Truncated,
                    receipt_digest: None,
                    observed_at: 100,
                    reason: Some("truncated".into()),
                }],
            }],
            diagnostics: vec![],
        };
        assert!(report.validate().is_err());

        report.conclusions[0].status = EvidenceStatus::Truncated;
        report.conclusions[0].value = None;
        report.review_required = true;
        assert!(report.validate().is_ok());

        report.conclusions[0].evidence[0].url = "javascript:alert(1)".into();
        assert!(report.validate().is_err());

        report.conclusions[0].evidence[0].url = "https://user:pass@one.example/a".into();
        assert!(report.validate().is_err());

        report.conclusions[0].evidence[0].url = "https://one.example/a".into();
        report.conclusions[0].evidence_cycle = 2;
        assert!(report.validate().is_err());
    }

    #[test]
    fn diff_classifies_added_changed_removed_and_status_transitions() {
        let older = WorkflowReport {
            version: WORKFLOW_REPORT_VERSION,
            cycle: 1,
            deferred: false,
            review_required: false,
            milestone: None,
            summary: Some("Cycle 1".into()),
            conclusions: vec![
                Conclusion {
                    key: "kept".into(),
                    value: Some("stable".into()),
                    status: EvidenceStatus::Verified,
                    changed: false,
                    evidence_cycle: 1,
                    reason: None,
                    evidence: vec![confirmed_evidence(
                        "a",
                        "one",
                        "https://one.example/a",
                        "stable",
                    )],
                },
                Conclusion {
                    key: "version".into(),
                    value: Some("1.85.0".into()),
                    status: EvidenceStatus::Verified,
                    changed: true,
                    evidence_cycle: 1,
                    reason: None,
                    evidence: vec![confirmed_evidence(
                        "a",
                        "one",
                        "https://one.example/a",
                        "1.85.0",
                    )],
                },
                Conclusion {
                    key: "dropped".into(),
                    value: Some("old".into()),
                    status: EvidenceStatus::Verified,
                    changed: false,
                    evidence_cycle: 1,
                    reason: None,
                    evidence: vec![confirmed_evidence(
                        "a",
                        "one",
                        "https://one.example/a",
                        "old",
                    )],
                },
                Conclusion {
                    key: "contested".into(),
                    value: Some("yes".into()),
                    status: EvidenceStatus::Verified,
                    changed: false,
                    evidence_cycle: 1,
                    reason: None,
                    evidence: vec![confirmed_evidence(
                        "a",
                        "one",
                        "https://one.example/a",
                        "yes",
                    )],
                },
            ],
            diagnostics: vec![],
        };
        let newer = WorkflowReport {
            version: WORKFLOW_REPORT_VERSION,
            cycle: 2,
            deferred: false,
            review_required: true,
            milestone: None,
            summary: Some("Cycle 2".into()),
            conclusions: vec![
                older.conclusions[0].clone(),
                Conclusion {
                    key: "version".into(),
                    value: Some("1.86.0".into()),
                    status: EvidenceStatus::Verified,
                    changed: true,
                    evidence_cycle: 2,
                    reason: None,
                    evidence: vec![confirmed_evidence(
                        "a",
                        "one",
                        "https://one.example/a",
                        "1.86.0",
                    )],
                },
                Conclusion {
                    key: "contested".into(),
                    value: None,
                    status: EvidenceStatus::Conflict,
                    changed: false,
                    evidence_cycle: 2,
                    reason: Some("disputed".into()),
                    evidence: vec![confirmed_evidence(
                        "a",
                        "one",
                        "https://one.example/a",
                        "no",
                    )],
                },
                Conclusion {
                    key: "edition".into(),
                    value: Some("2024".into()),
                    status: EvidenceStatus::Verified,
                    changed: true,
                    evidence_cycle: 2,
                    reason: None,
                    evidence: vec![confirmed_evidence(
                        "a",
                        "one",
                        "https://one.example/a",
                        "2024",
                    )],
                },
            ],
            diagnostics: vec![ReportDiagnostic {
                status: EvidenceStatus::Unverified,
                reason: "owner_review_required".into(),
                key: None,
                source: Some("a".into()),
                publisher: Some("one".into()),
                url: Some("https://private.example/nomination".into()),
                receipt_status: Some(ReceiptStatus::Confirmed),
                observed_at: Some(1_700_000_200),
            }],
        };

        let diff = WorkflowReport::diff(&older, &newer);
        assert_eq!(diff.from_cycle, 1);
        assert_eq!(diff.to_cycle, 2);
        assert_eq!(diff.unchanged, 1);
        let by_key: BTreeMap<&str, DiffKind> = diff
            .entries
            .iter()
            .map(|e| (e.key.as_str(), e.kind))
            .collect();
        assert_eq!(by_key["edition"], DiffKind::Added);
        assert_eq!(by_key["version"], DiffKind::Changed);
        assert_eq!(by_key["dropped"], DiffKind::Removed);
        assert_eq!(by_key["contested"], DiffKind::StatusChanged);
        let view = diff.to_ui_view("survey");
        assert!(view.is_valid());
        assert!(view.fallback.contains("1.85.0 -> 1.86.0"));
        assert!(view.fallback.contains("verified -> conflict"));

        let sanitized = newer.sanitized_for_export();
        assert!(sanitized.diagnostics.is_empty());
        let md = sanitized.to_markdown("survey", None, Some(WorkflowOutcome::Failed));
        assert!(!md.contains("private.example"));
        assert!(md.contains("1.86.0"));
    }
}
