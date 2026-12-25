use super::*;
use crate::plugin::runtime::WorkflowOutcome;
use jiff::Timestamp;
use std::collections::BTreeMap;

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
        owner_only: false,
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
            owner_only: false,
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
                owner_only: false,
            }],
            owner_only: false,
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
fn non_receipt_reported_conclusions_validate_render_and_stay_out_of_verified_only_export() {
    let mut report = WorkflowReport {
        version: WORKFLOW_REPORT_VERSION,
        cycle: 1,
        deferred: false,
        review_required: false,
        milestone: None,
        summary: Some("Correctness and test coverage approved.".into()),
        conclusions: vec![
            Conclusion {
                key: "recommendation".into(),
                value: Some("approved".into()),
                status: EvidenceStatus::Reported,
                changed: true,
                evidence_cycle: 1,
                reason: None,
                evidence: vec![],
                owner_only: false,
            },
            Conclusion {
                key: "correctness".into(),
                value: Some("approved: boundary checked".into()),
                status: EvidenceStatus::Reported,
                changed: true,
                evidence_cycle: 1,
                reason: None,
                evidence: vec![],
                owner_only: false,
            },
        ],
        diagnostics: vec![],
    };
    assert!(report.validate().is_ok());

    let view = report.to_ui_view(
        "audit",
        Timestamp::from_second(1_700_000_120).ok(),
        Some(WorkflowOutcome::Succeeded),
    );
    assert!(view.is_valid());
    assert!(!view.failed);
    assert!(view.fallback.contains("Cycle 1 · completed"));
    assert!(!view.fallback.contains("Cycle 1 · verified"));
    assert!(
        view.fallback
            .contains("[reported] recommendation = approved (cycle 1)")
    );

    // Public view retains public Reported conclusions; verified_only strips them
    // so non-receipt model judgments are never conflated with host-attested facts.
    assert_eq!(report.public_view().conclusions.len(), 2);
    assert!(report.sanitized_for_export(true).conclusions.is_empty());

    // Reported conclusions still require a non-empty value.
    report.conclusions[0].value = None;
    assert!(report.validate().is_err());
}

#[test]
fn diff_and_owner_only_visibility_preserve_invariants() {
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
                owner_only: false,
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
                owner_only: false,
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
                owner_only: false,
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
                owner_only: false,
            },
        ],
        diagnostics: vec![],
    };
    let mut private_ev = confirmed_evidence(
        "nom",
        "private-pub",
        "https://private.example/nom",
        "secret-quote",
    );
    private_ev.owner_only = true;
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
                evidence: vec![
                    confirmed_evidence("a", "one", "https://one.example/a", "1.86.0"),
                    private_ev.clone(),
                ],
                owner_only: false,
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
                owner_only: false,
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
                owner_only: false,
            },
            Conclusion {
                key: "private_note".into(),
                value: Some("internal".into()),
                status: EvidenceStatus::Verified,
                changed: true,
                evidence_cycle: 2,
                reason: Some("internal".into()),
                evidence: vec![private_ev.clone()],
                owner_only: true,
            },
            Conclusion {
                key: "only_private_backing".into(),
                value: Some("hidden".into()),
                status: EvidenceStatus::Verified,
                changed: true,
                evidence_cycle: 2,
                reason: None,
                evidence: vec![private_ev],
                owner_only: false,
            },
        ],
        diagnostics: vec![
            ReportDiagnostic {
                status: EvidenceStatus::Unverified,
                reason: "owner_review_required".into(),
                key: None,
                source: Some("a".into()),
                publisher: Some("one".into()),
                url: Some("https://private.example/nomination".into()),
                receipt_status: Some(ReceiptStatus::Confirmed),
                observed_at: Some(1_700_000_200),
                owner_only: true,
            },
            ReportDiagnostic {
                status: EvidenceStatus::Truncated,
                reason: "truncated".into(),
                key: Some("version".into()),
                source: Some("b".into()),
                publisher: Some("two".into()),
                url: Some("https://two.example/b".into()),
                receipt_status: Some(ReceiptStatus::Truncated),
                observed_at: Some(1_700_000_201),
                owner_only: false,
            },
        ],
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

    // Public projection drops all owner_only entries and any verified conclusion
    // left without public receipts, while keeping public diagnostics and valid invariants.
    let public = newer.public_view();
    assert!(public.validate().is_ok());
    assert_eq!(public.diagnostics.len(), 1);
    assert_eq!(public.diagnostics[0].reason, "truncated");
    assert!(public.conclusions.iter().all(|c| !c.owner_only));
    assert!(public.conclusions.iter().all(|c| c.key != "private_note"));
    assert!(
        public
            .conclusions
            .iter()
            .all(|c| c.key != "only_private_backing")
    );
    let md = public.to_markdown("survey", None, Some(WorkflowOutcome::Failed));
    assert!(!md.contains("private.example"));
    assert!(!md.contains("secret-quote"));
    assert!(md.contains("1.86.0"));
    assert!(md.contains("two.example"));

    // Verified-only export strips non-verified conclusions and all diagnostics.
    let verified = newer.sanitized_for_export(true);
    assert!(verified.validate().is_ok());
    assert!(verified.diagnostics.is_empty());
    assert!(
        verified
            .conclusions
            .iter()
            .all(|c| c.status == EvidenceStatus::Verified)
    );
    assert!(verified.conclusions.iter().all(|c| c.key != "contested"));

    // Diff sanitization removes owner_only evidence records.
    let sanitized_diff = diff.sanitized_for_export();
    assert!(
        sanitized_diff
            .entries
            .iter()
            .flat_map(|e| &e.evidence)
            .all(|ev| !ev.owner_only)
    );
}
