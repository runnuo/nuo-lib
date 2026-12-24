//! Size, depth, and node-count limits for untrusted `UiView` payloads.
//!
//! A Tool Plugin is an external process. A malformed or hostile plugin must
//! not be able to overflow the renderer's stack, blow up the transcript store,
//! or pin the UI with an unbounded tree. These limits are the single contract
//! every client validates against before rendering or persisting a view.

use std::fmt;

use crate::node::UiNode;
use crate::view::UiView;

/// Maximum nesting depth of `UiNode` children (root is depth 1).
pub const UI_VIEW_MAX_DEPTH: usize = 32;
/// Maximum total node count in one view tree.
pub const UI_VIEW_MAX_NODES: usize = 4096;
/// Maximum total UTF-8 bytes of human-visible text in one view.
pub const UI_VIEW_MAX_TEXT_BYTES: usize = 512 * 1024;
/// Maximum base64 bytes permitted in a single [`UiNode::Image`] payload.
pub const UI_VIEW_MAX_IMAGE_DATA_BYTES: usize = 2 * 1024 * 1024;
/// Maximum bytes kept when a failed view degrades to a plain-text fallback.
pub const UI_VIEW_DEGRADED_BYTES: usize = 8 * 1024;
/// Maximum summary bytes kept when degrading.
pub(crate) const DEGRADED_SUMMARY_BYTES: usize = 512;

/// Why a [`UiView`] exceeds the bounded contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiViewViolation {
    /// The node tree nested past [`UI_VIEW_MAX_DEPTH`].
    TooDeep { depth: usize },
    /// The node tree contained more than [`UI_VIEW_MAX_NODES`] nodes.
    TooManyNodes { limit: usize },
    /// The view carried more than [`UI_VIEW_MAX_TEXT_BYTES`] bytes of text.
    TooMuchText { bytes: usize, limit: usize },
}

impl fmt::Display for UiViewViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooDeep { depth } => {
                write!(
                    f,
                    "ui view nesting depth {depth} exceeds {UI_VIEW_MAX_DEPTH}"
                )
            }
            Self::TooManyNodes { limit } => {
                write!(f, "ui view contains more than {limit} nodes")
            }
            Self::TooMuchText { bytes, limit } => {
                write!(f, "ui view carries {bytes} text bytes, exceeding {limit}")
            }
        }
    }
}

impl std::error::Error for UiViewViolation {}

struct Counter {
    nodes: usize,
    bytes: usize,
}

impl Counter {
    fn text(&mut self, s: &str) -> Result<(), UiViewViolation> {
        self.bytes = self
            .bytes
            .checked_add(s.len())
            .ok_or(UiViewViolation::TooMuchText {
                bytes: usize::MAX,
                limit: UI_VIEW_MAX_TEXT_BYTES,
            })?;
        if self.bytes > UI_VIEW_MAX_TEXT_BYTES {
            return Err(UiViewViolation::TooMuchText {
                bytes: self.bytes,
                limit: UI_VIEW_MAX_TEXT_BYTES,
            });
        }
        Ok(())
    }
}

/// Validate a view tree against the bounded contract.
pub(crate) fn validate(view: &UiView) -> Result<(), UiViewViolation> {
    let mut counter = Counter { nodes: 0, bytes: 0 };
    if let Some(contract) = &view.contract {
        counter.text(contract)?;
    }
    if let Some(summary) = &view.summary {
        counter.text(summary)?;
    }
    counter.text(&view.fallback)?;

    let mut stack: Vec<(&UiNode, usize)> = vec![(&view.root, 1)];
    while let Some((node, depth)) = stack.pop() {
        if depth > UI_VIEW_MAX_DEPTH {
            return Err(UiViewViolation::TooDeep { depth });
        }
        counter.nodes += 1;
        if counter.nodes > UI_VIEW_MAX_NODES {
            return Err(UiViewViolation::TooManyNodes {
                limit: UI_VIEW_MAX_NODES,
            });
        }

        match node {
            UiNode::Stack { id, children, .. } => {
                counter.text(id)?;
                for child in children.iter().rev() {
                    stack.push((child, depth + 1));
                }
            }
            UiNode::Section {
                id,
                title,
                subtitle,
                children,
                ..
            } => {
                counter.text(id)?;
                counter.text(title)?;
                if let Some(sub) = subtitle {
                    counter.text(sub)?;
                }
                for child in children.iter().rev() {
                    stack.push((child, depth + 1));
                }
            }
            UiNode::Tabs { id, tabs } => {
                counter.text(id)?;
                for tab in tabs.iter().rev() {
                    counter.text(&tab.id)?;
                    counter.text(&tab.title)?;
                    stack.push((&tab.content, depth + 1));
                }
            }
            UiNode::Text { id, content, .. } => {
                counter.text(id)?;
                counter.text(content)?;
            }
            UiNode::Markdown { id, content } => {
                counter.text(id)?;
                counter.text(content)?;
            }
            UiNode::Badge { id, label, .. } => {
                counter.text(id)?;
                counter.text(label)?;
            }
            UiNode::KeyValue { id, items } => {
                counter.text(id)?;
                for item in items {
                    counter.text(&item.key)?;
                    counter.text(&item.value)?;
                }
            }
            UiNode::Code {
                id, lang, content, ..
            } => {
                counter.text(id)?;
                if let Some(lang) = lang {
                    counter.text(lang)?;
                }
                counter.text(content)?;
            }
            UiNode::Diff {
                id,
                path,
                old,
                new,
                warnings,
                ..
            } => {
                counter.text(id)?;
                counter.text(path)?;
                counter.text(old)?;
                counter.text(new)?;
                for warning in warnings {
                    counter.text(warning)?;
                }
            }
            UiNode::Terminal {
                id,
                command,
                lines,
                note,
                ..
            } => {
                counter.text(id)?;
                counter.text(command)?;
                for line in lines {
                    counter.text(&line.text)?;
                }
                if let Some(note) = note {
                    counter.text(note)?;
                }
            }
            UiNode::Table {
                id,
                columns,
                rows,
                caption,
                ..
            } => {
                counter.text(id)?;
                for col in columns {
                    counter.text(col)?;
                }
                for row in rows {
                    for cell in row {
                        counter.text(cell)?;
                    }
                }
                if let Some(caption) = caption {
                    counter.text(caption)?;
                }
            }
            UiNode::Tree {
                id, nodes, caption, ..
            } => {
                counter.text(id)?;
                if let Some(caption) = caption {
                    counter.text(caption)?;
                }
                let mut pending: Vec<(&crate::UiTreeNode, usize)> =
                    nodes.iter().rev().map(|n| (n, 0)).collect();
                while let Some((tree_node, tree_depth)) = pending.pop() {
                    if depth + tree_depth > UI_VIEW_MAX_DEPTH {
                        return Err(UiViewViolation::TooDeep {
                            depth: depth + tree_depth,
                        });
                    }
                    counter.text(&tree_node.id)?;
                    counter.text(&tree_node.label)?;
                    if let Some(detail) = &tree_node.detail {
                        counter.text(detail)?;
                    }
                    for child in tree_node.children.iter().rev() {
                        pending.push((child, tree_depth + 1));
                    }
                }
            }
            UiNode::List {
                id, items, caption, ..
            } => {
                counter.text(id)?;
                for item in items {
                    counter.text(&item.label)?;
                    if let Some(detail) = &item.detail {
                        counter.text(detail)?;
                    }
                    if let Some(badge) = &item.badge {
                        counter.text(badge)?;
                    }
                    if let Some(intent) = &item.intent {
                        match intent {
                            crate::UiIntent::OpenUrl { url } => counter.text(url)?,
                            crate::UiIntent::OpenFile { path, .. } => counter.text(path)?,
                            crate::UiIntent::Copy { text } => counter.text(text)?,
                        }
                    }
                }
                if let Some(caption) = caption {
                    counter.text(caption)?;
                }
            }
            UiNode::Image {
                id,
                mime,
                alt,
                data,
                ..
            } => {
                counter.text(id)?;
                counter.text(mime)?;
                if let Some(alt) = alt {
                    counter.text(alt)?;
                }
                if let Some(data) = data
                    && data.len() > UI_VIEW_MAX_IMAGE_DATA_BYTES
                {
                    return Err(UiViewViolation::TooMuchText {
                        bytes: data.len(),
                        limit: UI_VIEW_MAX_IMAGE_DATA_BYTES,
                    });
                }
            }
            UiNode::Progress { id, message, .. } => {
                counter.text(id)?;
                counter.text(message)?;
            }
            UiNode::Unknown => {}
        }
    }
    Ok(())
}

/// Return a display-safe prefix of `view.fallback` (at most `max_bytes` bytes,
/// cut on a UTF-8 boundary). Used when a view fails validation and clients must
/// degrade to plain text without echoing an unbounded payload.
pub fn bounded_fallback(view: &UiView, max_bytes: usize) -> &str {
    let text = view.fallback.as_str();
    if text.len() <= max_bytes {
        return text;
    }
    let mut end = max_bytes;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}
