//! Structured, bounded workflow report contract shared by Server, CLI, and Desktop.
//!
//! Workflows may emit a [`WorkflowReport`] alongside their plain-text report so
//! users can trace every conclusion to its cycle, source, publisher, verbatim
//! quote, read receipt, and observation timestamp while keeping plain-text and
//! legacy reports readable.
//!
//! Visibility is expressed structurally via `owner_only: bool` on conclusions,
//! evidence records, and diagnostics so remote shared report actions and public
//! exports enforce one consistent redaction boundary without plugin-specific
//! string matching.

mod diff;
mod render;
#[cfg(test)]
mod tests;

pub use diff::{ConclusionDiff, DiffKind, WorkflowReportDiff};

use nuo_ui_view::UiTone;
use serde::{Deserialize, Serialize};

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
    /// Completed non-receipt workflow verdict (e.g. review or local triage)
    /// that does not claim host-attested external read receipts.
    Reported,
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
            Self::Reported => "reported",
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
            Self::Reported => UiTone::Accent,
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
    /// When true, visible only to the local owner and stripped from remote
    /// shared report views and public exports.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owner_only: bool,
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
    /// When true, visible only to the local owner and stripped from remote
    /// shared report views and public exports.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owner_only: bool,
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
    /// When true, visible only to the local owner and stripped from remote
    /// shared report views and public exports.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub owner_only: bool,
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

/// Canonicalize an HTTP/HTTPS report URL (no credentials, no control chars).
#[must_use]
pub fn normalize_url(value: &str) -> Option<String> {
    if value.is_empty() || value.len() > 2048 || value.chars().any(char::is_control) {
        return None;
    }
    let parsed = url::Url::parse(value).ok()?;
    (matches!(parsed.scheme(), "http" | "https")
        && parsed.host_str().is_some()
        && parsed.username().is_empty()
        && parsed.password().is_none())
    .then(|| parsed.to_string())
}

fn valid_url(value: &str) -> bool {
    normalize_url(value).is_some()
}

fn valid_digest(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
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
            if conclusion.status == EvidenceStatus::Reported && conclusion.value.is_none() {
                return Err("reported conclusion requires a value".into());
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

    /// Return the public projection safe for remote shared `Operation::Report`
    /// views: strips all `owner_only` conclusions, evidence records, and
    /// diagnostics while preserving `validate()` invariants.
    #[must_use]
    pub fn public_view(&self) -> Self {
        self.sanitized_for_export(false)
    }

    /// Filter out `owner_only` entries (and, when `verified_only` is true, all
    /// non-`verified` conclusions and diagnostics) before sharing or exporting.
    /// Always preserves [`WorkflowReport::validate`] invariants.
    #[must_use]
    pub fn sanitized_for_export(&self, verified_only: bool) -> Self {
        let conclusions = self
            .conclusions
            .iter()
            .filter(|c| !c.owner_only)
            .filter(|c| !verified_only || c.status == EvidenceStatus::Verified)
            .filter_map(|c| {
                let mut cloned = c.clone();
                cloned.evidence.retain(|ev| !ev.owner_only);
                // Never leave a verified conclusion without public backing receipts.
                if cloned.status == EvidenceStatus::Verified && cloned.evidence.is_empty() {
                    return None;
                }
                Some(cloned)
            })
            .collect();
        let diagnostics = if verified_only {
            Vec::new()
        } else {
            self.diagnostics
                .iter()
                .filter(|d| !d.owner_only)
                .cloned()
                .collect()
        };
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
}
