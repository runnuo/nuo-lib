//! Deterministic plain-text, Markdown, and declarative [`UiView`] projections
//! shared by Server, CLI, and Desktop for [`WorkflowReport`] and [`WorkflowReportDiff`].

use super::{
    ConclusionDiff, DiffKind, EvidenceRecord, EvidenceStatus, ReceiptStatus, ReportDiagnostic,
    WorkflowReport, WorkflowReportDiff,
};
use crate::plugin::runtime::WorkflowOutcome;
use jiff::Timestamp;
use nuo_ui_view::{UiIntent, UiKeyValue, UiListItem, UiNode, UiTone, UiView};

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

impl WorkflowReport {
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

impl WorkflowReportDiff {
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
