//! Declarative, client-agnostic plugin UI presentation contract ([ADR-0021]).
//!
//! A Tool Plugin may optionally emit a [`UiView`] alongside its model-facing
//! observation text. Both `nuo-cli` (TUI) and `nuo-desktop` (Optics native GPU)
//! render any [`UiView`] through a single universal primitive interpreter,
//! eliminating per-tool client hardcoding and WebView runtimes.
//!
//! When a tool omits a [`UiView`], clients automatically render their
//! universal fallback template (tool name, status, arguments, raw output).

use serde::{Deserialize, Serialize};

use crate::stream::ShellStream;
use crate::tool_output::PatchOp;

/// Current schema version for [`UiView`] payloads.
pub const UI_VIEW_SCHEMA_VERSION: u32 = 1;

fn default_ui_view_version() -> u32 {
    UI_VIEW_SCHEMA_VERSION
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_default_tone(tone: &UiTone) -> bool {
    *tone == UiTone::Default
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
    /// Optional concise summary shown in the collapsed tool card header
    /// (e.g. `"src/lib.rs (+12 -3)"`, `"exit 0 · 42 lines"`, `"8 matches"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Hint that this view is most useful expanded by default (e.g. a file diff).
    #[serde(default, skip_serializing_if = "is_false")]
    pub default_expanded: bool,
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
            summary: None,
            default_expanded: false,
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

    /// Visit every human-visible text field in this view in place (used by
    /// security secret-scrubbing so no credential can leak via `UiView`).
    pub fn visit_text_mut(&mut self, f: &mut impl FnMut(&mut String)) {
        if let Some(summary) = &mut self.summary {
            f(summary);
        }
        f(&mut self.fallback);
        self.root.visit_text_mut(f);
    }
}

/// Semantic color/emphasis tone interpreted by each client's theme.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiTone {
    #[default]
    Default,
    Muted,
    Accent,
    Success,
    Warning,
    Danger,
}

/// Flex stack axis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StackDirection {
    Row,
    #[default]
    Column,
}

/// One key/value metadata entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiKeyValue {
    pub key: String,
    pub value: String,
    #[serde(default, skip_serializing_if = "is_default_tone")]
    pub tone: UiTone,
    #[serde(default, skip_serializing_if = "is_false")]
    pub mono: bool,
}

impl UiKeyValue {
    pub fn new(key: impl Into<String>, value: impl Into<String>) -> Self {
        Self {
            key: key.into(),
            value: value.into(),
            tone: UiTone::Default,
            mono: false,
        }
    }

    #[must_use]
    pub fn with_tone(mut self, tone: UiTone) -> Self {
        self.tone = tone;
        self
    }

    #[must_use]
    pub fn mono(mut self) -> Self {
        self.mono = true;
        self
    }
}

/// One interleaved line in a [`UiNode::Terminal`] view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTerminalLine {
    pub stream: ShellStream,
    pub text: String,
}

/// One entry in a [`UiNode::List`] view (matches, search hits, checklists, files).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiListItem {
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub badge: Option<String>,
    #[serde(default, skip_serializing_if = "is_default_tone")]
    pub tone: UiTone,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub checked: Option<bool>,
}

impl UiListItem {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            detail: None,
            badge: None,
            tone: UiTone::Default,
            checked: None,
        }
    }

    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        let text = detail.into();
        if !text.is_empty() {
            self.detail = Some(text);
        }
        self
    }

    #[must_use]
    pub fn with_badge(mut self, badge: impl Into<String>) -> Self {
        let text = badge.into();
        if !text.is_empty() {
            self.badge = Some(text);
        }
        self
    }

    #[must_use]
    pub fn with_tone(mut self, tone: UiTone) -> Self {
        self.tone = tone;
        self
    }

    #[must_use]
    pub fn with_checked(mut self, checked: bool) -> Self {
        self.checked = Some(checked);
        self
    }
}

/// One node in a [`UiNode::Tree`] view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTreeNode {
    pub id: String,
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(default, skip_serializing_if = "is_default_tone")]
    pub tone: UiTone,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<UiTreeNode>,
}

impl UiTreeNode {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            detail: None,
            tone: UiTone::Default,
            children: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_detail(mut self, detail: impl Into<String>) -> Self {
        let text = detail.into();
        if !text.is_empty() {
            self.detail = Some(text);
        }
        self
    }

    #[must_use]
    pub fn with_children(mut self, children: Vec<UiTreeNode>) -> Self {
        self.children = children;
        self
    }
}

/// One tab inside [`UiNode::Tabs`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UiTab {
    pub id: String,
    pub title: String,
    pub content: UiNode,
}

/// Orthogonal semantic UI primitives rendered natively by CLI and Desktop.
///
/// Unknown future variants deserialize into [`UiNode::Unknown`] so older
/// clients never fail wire framing or transcript loading (`[INV-UIVIEW-02]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UiNode {
    /// Linear horizontal or vertical stack of child nodes.
    Stack {
        id: String,
        #[serde(default)]
        direction: StackDirection,
        #[serde(default)]
        children: Vec<UiNode>,
    },
    /// Titled grouping, optionally collapsible.
    Section {
        id: String,
        title: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        subtitle: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        collapsible: bool,
        #[serde(default = "default_true")]
        default_open: bool,
        #[serde(default)]
        children: Vec<UiNode>,
    },
    /// Tabbed container switching among named child views.
    Tabs {
        id: String,
        #[serde(default)]
        tabs: Vec<UiTab>,
    },
    /// Styled plain text (wrapping).
    Text {
        id: String,
        content: String,
        #[serde(default, skip_serializing_if = "is_default_tone")]
        tone: UiTone,
        #[serde(default, skip_serializing_if = "is_false")]
        mono: bool,
    },
    /// Rich Markdown prose.
    Markdown { id: String, content: String },
    /// Compact semantic status pill.
    Badge {
        id: String,
        label: String,
        #[serde(default, skip_serializing_if = "is_default_tone")]
        tone: UiTone,
    },
    /// Aligned key/value metadata table.
    KeyValue {
        id: String,
        #[serde(default)]
        items: Vec<UiKeyValue>,
    },
    /// Syntax-highlighted source/data block with optional line numbering.
    Code {
        id: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lang: Option<String>,
        content: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        start_line: Option<usize>,
        #[serde(default, skip_serializing_if = "is_false")]
        truncated: bool,
    },
    /// Structured before/after file or text diff.
    Diff {
        id: String,
        path: String,
        op: PatchOp,
        old: String,
        new: String,
        #[serde(default)]
        start_line: usize,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        warnings: Vec<String>,
    },
    /// Command execution log with interleaved stdout/stderr and exit code.
    Terminal {
        id: String,
        command: String,
        #[serde(default)]
        lines: Vec<UiTerminalLine>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        exit: Option<i32>,
        #[serde(default, skip_serializing_if = "is_false")]
        truncated: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Tabular data with column headers.
    Table {
        id: String,
        #[serde(default)]
        columns: Vec<String>,
        #[serde(default)]
        rows: Vec<Vec<String>>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        truncated: bool,
    },
    /// Hierarchical tree view.
    Tree {
        id: String,
        #[serde(default)]
        nodes: Vec<UiTreeNode>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        truncated: bool,
    },
    /// Structured list (search results, file entries, checklists, diagnostics).
    List {
        id: String,
        #[serde(default)]
        items: Vec<UiListItem>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        caption: Option<String>,
        #[serde(default, skip_serializing_if = "is_false")]
        truncated: bool,
    },
    /// Forward-compatible catch-all for node types introduced by newer plugins.
    #[serde(other)]
    Unknown,
}

fn default_true() -> bool {
    true
}

impl UiNode {
    pub fn column(id: impl Into<String>, children: Vec<UiNode>) -> Self {
        Self::Stack {
            id: id.into(),
            direction: StackDirection::Column,
            children,
        }
    }

    pub fn row(id: impl Into<String>, children: Vec<UiNode>) -> Self {
        Self::Stack {
            id: id.into(),
            direction: StackDirection::Row,
            children,
        }
    }

    pub fn text(id: impl Into<String>, content: impl Into<String>) -> Self {
        Self::Text {
            id: id.into(),
            content: content.into(),
            tone: UiTone::Default,
            mono: false,
        }
    }

    pub fn markdown(id: impl Into<String>, content: impl Into<String>) -> Self {
        Self::Markdown {
            id: id.into(),
            content: content.into(),
        }
    }

    pub fn badge(id: impl Into<String>, label: impl Into<String>, tone: UiTone) -> Self {
        Self::Badge {
            id: id.into(),
            label: label.into(),
            tone,
        }
    }

    pub fn key_value(id: impl Into<String>, items: Vec<UiKeyValue>) -> Self {
        Self::KeyValue {
            id: id.into(),
            items,
        }
    }

    pub fn code(
        id: impl Into<String>,
        lang: Option<String>,
        content: impl Into<String>,
        start_line: Option<usize>,
    ) -> Self {
        Self::Code {
            id: id.into(),
            lang,
            content: content.into(),
            start_line,
            truncated: false,
        }
    }

    pub fn table(id: impl Into<String>, columns: Vec<String>, rows: Vec<Vec<String>>) -> Self {
        Self::Table {
            id: id.into(),
            columns,
            rows,
            caption: None,
            truncated: false,
        }
    }

    pub fn list(id: impl Into<String>, items: Vec<UiListItem>) -> Self {
        Self::List {
            id: id.into(),
            items,
            caption: None,
            truncated: false,
        }
    }

    /// Recursively visit every human-visible string in this node subtree.
    pub fn visit_text_mut(&mut self, f: &mut impl FnMut(&mut String)) {
        match self {
            Self::Stack { children, .. } => {
                for child in children {
                    child.visit_text_mut(f);
                }
            }
            Self::Section {
                title,
                subtitle,
                children,
                ..
            } => {
                f(title);
                if let Some(sub) = subtitle {
                    f(sub);
                }
                for child in children {
                    child.visit_text_mut(f);
                }
            }
            Self::Tabs { tabs, .. } => {
                for tab in tabs {
                    f(&mut tab.title);
                    tab.content.visit_text_mut(f);
                }
            }
            Self::Text { content, .. } | Self::Markdown { content, .. } => f(content),
            Self::Badge { label, .. } => f(label),
            Self::KeyValue { items, .. } => {
                for kv in items {
                    f(&mut kv.key);
                    f(&mut kv.value);
                }
            }
            Self::Code { content, .. } => f(content),
            Self::Diff {
                path,
                old,
                new,
                warnings,
                ..
            } => {
                f(path);
                f(old);
                f(new);
                for w in warnings {
                    f(w);
                }
            }
            Self::Terminal {
                command,
                lines,
                note,
                ..
            } => {
                f(command);
                for line in lines {
                    f(&mut line.text);
                }
                if let Some(n) = note {
                    f(n);
                }
            }
            Self::Table {
                columns,
                rows,
                caption,
                ..
            } => {
                for col in columns {
                    f(col);
                }
                for row in rows {
                    for cell in row {
                        f(cell);
                    }
                }
                if let Some(cap) = caption {
                    f(cap);
                }
            }
            Self::Tree { nodes, caption, .. } => {
                fn visit_tree(nodes: &mut [UiTreeNode], f: &mut impl FnMut(&mut String)) {
                    for node in nodes {
                        f(&mut node.label);
                        if let Some(detail) = &mut node.detail {
                            f(detail);
                        }
                        visit_tree(&mut node.children, f);
                    }
                }
                visit_tree(nodes, f);
                if let Some(cap) = caption {
                    f(cap);
                }
            }
            Self::List { items, caption, .. } => {
                for item in items {
                    f(&mut item.label);
                    if let Some(detail) = &mut item.detail {
                        f(detail);
                    }
                    if let Some(badge) = &mut item.badge {
                        f(badge);
                    }
                }
                if let Some(cap) = caption {
                    f(cap);
                }
            }
            Self::Unknown => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_view_roundtrips_through_json() {
        let view = UiView::new(
            UiNode::column(
                "root",
                vec![
                    UiNode::key_value("meta", vec![UiKeyValue::new("Query", "fn main").mono()]),
                    UiNode::table(
                        "hits",
                        vec!["File".into(), "Line".into()],
                        vec![vec!["src/main.rs".into(), "1".into()]],
                    ),
                ],
            ),
            "src/main.rs:1 fn main",
        )
        .with_summary("1 match in src/main.rs")
        .with_default_expanded(true);

        let json = serde_json::to_string(&view).unwrap();
        let restored: UiView = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, view);
        assert_eq!(restored.version, UI_VIEW_SCHEMA_VERSION);
    }

    #[test]
    fn unknown_node_deserializes_cleanly_for_forward_compatibility() {
        let future_json = r#"{
            "version": 99,
            "summary": "future chart",
            "fallback": "fallback plain text",
            "root": {
                "type": "future_flamegraph",
                "id": "fg1",
                "samples": [1, 2, 3]
            }
        }"#;

        let parsed: UiView = serde_json::from_str(future_json).unwrap();
        assert_eq!(parsed.version, 99);
        assert_eq!(parsed.fallback, "fallback plain text");
        assert_eq!(parsed.root, UiNode::Unknown);
    }

    #[test]
    fn message_to_wire_strips_ui_view_while_transcript_preserves_it() {
        use crate::message::{Message, ToolCall};
        use crate::transcript::TranscriptEntry;

        let call = ToolCall::new("c1", "custom_tool", "{}");
        let view = UiView::new(UiNode::text("t", "hello"), "hello")
            .with_summary("custom summary")
            .with_default_expanded(true);
        let msg = Message::tool_result(&call, "hello").with_ui_view(Some(view.clone()));

        assert!(
            msg.to_wire().ui_view.is_none(),
            "models must never see persisted UiView payloads"
        );

        let entry = TranscriptEntry::from_message(1, &msg);
        let restored = entry.to_message().expect("message entry");
        assert_eq!(restored.ui_view, Some(view));
    }

    #[test]
    fn tool_output_to_ui_view_projects_structured_variants_and_omits_plain_text() {
        use crate::tool_output::ToolOutput;

        assert!(ToolOutput::text("plain").to_ui_view().is_none());

        let patch = ToolOutput::Patch {
            path: "src/lib.rs".into(),
            op: PatchOp::Edit,
            old: "a\n".into(),
            new: "b\n".into(),
            start_line: 1,
            warnings: Vec::new(),
        };
        let patch_view = patch.to_ui_view().expect("patch should project to UiView");
        assert!(patch_view.default_expanded);
        assert!(matches!(patch_view.root, UiNode::Diff { .. }));

        let custom = ToolOutput::view(
            "model text",
            UiView::new(UiNode::text("n", "human text"), "model text").with_summary("ok"),
        );
        assert_eq!(custom.to_text(), "model text");
        assert_eq!(
            custom.to_ui_view().and_then(|v| v.summary),
            Some("ok".to_string())
        );
    }
}
