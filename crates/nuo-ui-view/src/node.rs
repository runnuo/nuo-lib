use serde::{Deserialize, Serialize};

use crate::canvas::{UiCanvas, UiCanvasOp};
use crate::is_false;
use crate::primitives::{
    PatchOp, ShellTermination, UiKeyValue, UiListItem, UiTab, UiTerminalLine, UiTone, UiTreeNode,
    is_default_tone,
};

/// Flex stack axis.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StackDirection {
    Row,
    #[default]
    Column,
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
        #[serde(default)]
        termination: ShellTermination,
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
    /// Embedded or described image output (e.g. from file read or screenshot).
    Image {
        id: String,
        mime: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        alt: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        bytes_len: Option<usize>,
        /// Optional base64-encoded image payload for graphical clients.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        data: Option<String>,
    },
    /// Progress indicator for long-running or staged tool work.
    Progress {
        id: String,
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        current: Option<u64>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        total: Option<u64>,
    },
    /// Bounded, pure-data 2D vector canvas rendered natively or off-thread by
    /// graphical clients and summarized by terminal clients ([ADR-0039]).
    Canvas {
        id: String,
        width: u32,
        height: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        description: Option<String>,
        #[serde(default)]
        ops: Vec<UiCanvasOp>,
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

    pub fn image(id: impl Into<String>, mime: impl Into<String>) -> Self {
        Self::Image {
            id: id.into(),
            mime: mime.into(),
            alt: None,
            bytes_len: None,
            data: None,
        }
    }

    pub fn progress(
        id: impl Into<String>,
        message: impl Into<String>,
        current: Option<u64>,
        total: Option<u64>,
    ) -> Self {
        Self::Progress {
            id: id.into(),
            message: message.into(),
            current,
            total,
        }
    }

    pub fn canvas(id: impl Into<String>, canvas: UiCanvas) -> Self {
        canvas.into_node(id)
    }

    /// Iteratively visit every human-visible string in this node subtree.
    ///
    /// Traversal is bounded by [`crate::UI_VIEW_MAX_DEPTH`],
    /// [`crate::UI_VIEW_MAX_NODES`], and [`crate::UI_VIEW_MAX_ITEMS`] so a
    /// hostile tree can never overflow the stack or spin the CPU.
    pub fn visit_text_mut(&mut self, f: &mut impl FnMut(&mut String)) {
        let mut stack: Vec<(&mut UiNode, usize)> = vec![(self, 1)];
        let mut node_budget = crate::UI_VIEW_MAX_NODES;
        let mut item_budget = crate::UI_VIEW_MAX_ITEMS;
        while let Some((node, depth)) = stack.pop() {
            if depth > crate::UI_VIEW_MAX_DEPTH || node_budget == 0 {
                continue;
            }
            node_budget -= 1;
            match node {
                Self::Stack { children, .. } => {
                    for child in children.iter_mut().rev() {
                        stack.push((child, depth + 1));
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
                    for child in children.iter_mut().rev() {
                        stack.push((child, depth + 1));
                    }
                }
                Self::Tabs { tabs, .. } => {
                    for tab in tabs.iter_mut().rev() {
                        if item_budget == 0 {
                            break;
                        }
                        item_budget -= 1;
                        f(&mut tab.title);
                        stack.push((&mut tab.content, depth + 1));
                    }
                }
                Self::Text { content, .. } | Self::Markdown { content, .. } => f(content),
                Self::Badge { label, .. } => f(label),
                Self::KeyValue { items, .. } => {
                    for kv in items {
                        if item_budget == 0 {
                            break;
                        }
                        item_budget -= 1;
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
                        if item_budget == 0 {
                            break;
                        }
                        item_budget -= 1;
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
                        if item_budget == 0 {
                            break;
                        }
                        item_budget -= 1;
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
                        if item_budget == 0 {
                            break;
                        }
                        item_budget -= 1;
                        f(col);
                    }
                    'rows: for row in rows {
                        for cell in row {
                            if item_budget == 0 {
                                break 'rows;
                            }
                            item_budget -= 1;
                            f(cell);
                        }
                    }
                    if let Some(cap) = caption {
                        f(cap);
                    }
                }
                Self::Tree { nodes, caption, .. } => {
                    let mut pending: Vec<(&mut UiTreeNode, usize)> =
                        nodes.iter_mut().rev().map(|n| (n, depth + 1)).collect();
                    while let Some((tree_node, tree_depth)) = pending.pop() {
                        if tree_depth > crate::UI_VIEW_MAX_DEPTH || item_budget == 0 {
                            continue;
                        }
                        item_budget -= 1;
                        f(&mut tree_node.label);
                        if let Some(detail) = &mut tree_node.detail {
                            f(detail);
                        }
                        for child in tree_node.children.iter_mut().rev() {
                            pending.push((child, tree_depth + 1));
                        }
                    }
                    if let Some(cap) = caption {
                        f(cap);
                    }
                }
                Self::List { items, caption, .. } => {
                    for item in items {
                        if item_budget == 0 {
                            break;
                        }
                        item_budget -= 1;
                        f(&mut item.label);
                        if let Some(detail) = &mut item.detail {
                            f(detail);
                        }
                        if let Some(badge) = &mut item.badge {
                            f(badge);
                        }
                        if let Some(intent) = &mut item.intent {
                            match intent {
                                crate::UiIntent::OpenUrl { url } => f(url),
                                crate::UiIntent::OpenFile { path, .. } => f(path),
                                crate::UiIntent::Copy { text } => f(text),
                            }
                        }
                    }
                    if let Some(cap) = caption {
                        f(cap);
                    }
                }
                Self::Image { mime, alt, .. } => {
                    f(mime);
                    if let Some(alt) = alt {
                        f(alt);
                    }
                }
                Self::Progress { message, .. } => {
                    f(message);
                }
                Self::Canvas {
                    title,
                    description,
                    ops,
                    ..
                } => {
                    if let Some(t) = title {
                        f(t);
                    }
                    if let Some(d) = description {
                        f(d);
                    }
                    for op in ops {
                        if item_budget == 0 {
                            break;
                        }
                        item_budget -= 1;
                        if let UiCanvasOp::Label { text, .. } = op {
                            f(text);
                        }
                    }
                }
                Self::Unknown => {}
            }
        }
    }
}
