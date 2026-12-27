//! Versioned JSON fixtures for adapter tests. No production host is linked.
//! Each case contains a synthetic request and its expected observation.
//! A consumer can deserialize directly into its own input and output types.

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::Value;
use std::collections::HashSet;

/// One named observation. The expected value stays outside the adapter input.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case<I = Value, E = Value> {
    pub id: String,
    pub input: I,
    pub expected: E,
}

/// A versioned fixture file shared by the reference adapter and other consumers.
#[derive(Debug, Clone, Copy)]
pub struct Suite {
    pub name: &'static str,
    pub json: &'static str,
}

impl Suite {
    /// Refuse an empty suite, an unsupported version or ambiguous case names.
    pub fn cases<I: DeserializeOwned, E: DeserializeOwned>(
        self,
    ) -> Result<Vec<Case<I, E>>, String> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Document<I, E> {
            version: u32,
            suite: String,
            cases: Vec<Case<I, E>>,
        }

        let document: Document<I, E> =
            serde_json::from_str(self.json).map_err(|err| format!("{}: {err}", self.name))?;
        if document.version != 1 || document.suite != self.name || document.cases.is_empty() {
            return Err(format!(
                "{}: invalid suite name, version or case count",
                self.name
            ));
        }
        let mut seen = HashSet::new();
        for case in &document.cases {
            if case.id.trim().is_empty() || !seen.insert(&case.id) {
                return Err(format!(
                    "{}: empty or duplicate case ID {:?}",
                    self.name, case.id
                ));
            }
        }
        Ok(document.cases)
    }
}

macro_rules! suite {
    ($name:literal) => {
        Suite {
            name: $name,
            json: include_str!(concat!("../vectors/", $name, ".json")),
        }
    };
}

pub const DELEGATION_AUTHORITY: Suite = suite!("delegation_authority");
pub const DELEGATED_PACKAGE_PERMISSIONS: Suite = suite!("delegated_package_permissions");
pub const FORM_SUBMISSION: Suite = suite!("form_submission");
pub const CODE_CHANGE: Suite = suite!("code_change");
pub const WORKFLOW_ACTIONS: Suite = suite!("workflow_actions");
pub const WORKFLOW_RECEIPTS: Suite = suite!("workflow_receipts");
pub const REVIEW_COMPATIBILITY: Suite = suite!("review_compatibility");

/// All suites in deterministic order.
pub const SUITES: &[Suite] = &[
    DELEGATION_AUTHORITY,
    DELEGATED_PACKAGE_PERMISSIONS,
    CODE_CHANGE,
    FORM_SUBMISSION,
    WORKFLOW_ACTIONS,
    WORKFLOW_RECEIPTS,
    REVIEW_COMPATIBILITY,
];
