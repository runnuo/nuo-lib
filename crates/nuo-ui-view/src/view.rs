use serde::{Deserialize, Serialize};

use crate::is_false;
use crate::node::UiNode;

/// Current schema version for [`UiView`] payloads.
pub const UI_VIEW_SCHEMA_VERSION: u32 = 1;

fn default_ui_view_version() -> u32 {
    UI_VIEW_SCHEMA_VERSION
}

/// Pure-data declarative presentation emitted by a Tool Plugin.
///
/// Persisted alongside `Role::Tool` transcript messages so historical threads
/// render identically even after the producing plugin is upgraded or removed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiView {
    /// Schema version for forward-compatible degradation.
    #[serde(default = "default_ui_view_version")]
    pub version: u32,
    /// Semantic type of the root, independent of the generic view schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub contract: Option<String>,
    /// Optional concise summary shown in the collapsed tool card header
    /// (e.g. `"src/lib.rs (+12 -3)"`, `"exit 0 · 42 lines"`, `"8 matches"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Hint that this view is most useful expanded by default (e.g. a file diff).
    #[serde(default, skip_serializing_if = "is_false")]
    pub default_expanded: bool,
    /// Whether the producing call failed. Persisted with the view so restored
    /// transcripts keep the failure classification (tone, disclosure, status).
    #[serde(default, skip_serializing_if = "is_false")]
    pub failed: bool,
    /// Mandatory plain-text fallback for older clients, unknown nodes, and
    /// headless text projections.
    pub fallback: String,
    /// Root node of the declarative presentation tree.
    pub root: UiNode,
}

impl UiView {
    /// Construct a new [`UiView`] with the current schema version.
    pub fn new(root: UiNode, fallback: impl Into<String>) -> Self {
        Self {
            version: UI_VIEW_SCHEMA_VERSION,
            contract: None,
            summary: None,
            default_expanded: false,
            failed: false,
            fallback: fallback.into(),
            root,
        }
    }

    /// Attach a concise one-line summary for collapsed tool headers.
    #[must_use]
    pub fn with_summary(mut self, summary: impl Into<String>) -> Self {
        let text = summary.into();
        if !text.trim().is_empty() {
            self.summary = Some(text);
        }
        self
    }

    /// Suggest whether the hosting client should open this view expanded.
    #[must_use]
    pub fn with_default_expanded(mut self, expanded: bool) -> Self {
        self.default_expanded = expanded;
        self
    }

    /// Mark whether the producing call failed.
    #[must_use]
    pub fn with_failed(mut self, failed: bool) -> Self {
        self.failed = failed;
        self
    }

    /// Check the bounded contract (depth, node count, text bytes).
    pub fn validate(&self) -> Result<(), crate::UiViewViolation> {
        crate::validate::validate(self)
    }

    /// Whether this view satisfies the bounded contract.
    pub fn is_valid(&self) -> bool {
        self.validate().is_ok()
    }

    /// Return `Some(self)` only when the view satisfies the bounded contract.
    #[must_use]
    pub fn into_valid(self) -> Option<Self> {
        self.is_valid().then_some(self)
    }

    /// Return `self` when valid, otherwise a bounded one-node text view that
    /// preserves `failed` and a size-capped fallback. Never over-limit.
    #[must_use]
    pub fn into_bounded(self) -> Self {
        if self.is_valid() {
            return self;
        }
        let fallback =
            crate::validate::bounded_fallback(&self, crate::UI_VIEW_DEGRADED_BYTES).to_string();
        let summary = self.summary.as_deref().map(|s| {
            let end = s
                .char_indices()
                .map(|(i, c)| i + c.len_utf8())
                .take_while(|&end| end <= crate::validate::DEGRADED_SUMMARY_BYTES)
                .last()
                .unwrap_or(0);
            s[..end].to_string()
        });
        Self {
            version: UI_VIEW_SCHEMA_VERSION,
            contract: None,
            summary,
            default_expanded: self.default_expanded,
            failed: self.failed,
            fallback: fallback.clone(),
            root: UiNode::text("degraded", fallback),
        }
    }

    /// Visit every human-visible text field in this view in place (used by
    /// security secret-scrubbing so no credential can leak via `UiView`).
    ///
    /// Traversal is depth-bounded so a malformed tree cannot overflow the
    /// stack; run [`Self::validate`] to detect and reject over-limit views.
    pub fn visit_text_mut(&mut self, f: &mut impl FnMut(&mut String)) {
        if let Some(summary) = &mut self.summary {
            f(summary);
        }
        f(&mut self.fallback);
        self.root.visit_text_mut(f);
    }

    /// Clear heavy base64 image payloads from every [`UiNode::Image`] in this
    /// view while preserving `mime`, `alt`, and `bytes_len`. Used when
    /// projecting historical transcripts over wire frames so screenshot-heavy
    /// threads stay well within frame size limits.
    pub fn strip_image_data(&mut self) {
        let mut stack: Vec<(&mut UiNode, usize)> = vec![(&mut self.root, 1)];
        let mut visited = 0usize;
        while let Some((node, depth)) = stack.pop() {
            if depth > crate::UI_VIEW_MAX_DEPTH || visited >= crate::UI_VIEW_MAX_NODES {
                continue;
            }
            visited += 1;
            match node {
                UiNode::Image { data, .. } => {
                    *data = None;
                }
                UiNode::Stack { children, .. } | UiNode::Section { children, .. } => {
                    for child in children {
                        stack.push((child, depth + 1));
                    }
                }
                UiNode::Tabs { tabs, .. } => {
                    for tab in tabs {
                        stack.push((&mut tab.content, depth + 1));
                    }
                }
                _ => {}
            }
        }
    }
}
