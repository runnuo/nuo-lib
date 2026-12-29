//! Size, depth, node-count, leaf-item, image, and canvas limits for untrusted
//! `UiView` payloads ([ADR-0028], [ADR-0039]).
//!
//! A Tool Plugin is an external process. A malformed or hostile plugin must
//! not be able to overflow the renderer's stack, blow up the transcript store,
//! or pin the UI with an unbounded tree, table, image batch, or vector scene.
//! These limits are the single contract every client validates against before
//! rendering or persisting a view.

use std::fmt;

use crate::canvas::{UiCanvasOp, UiStroke};
use crate::node::UiNode;
use crate::view::UiView;

/// Maximum nesting depth of `UiNode` and `UiTreeNode` children (root is depth 1).
pub const UI_VIEW_MAX_DEPTH: usize = 32;
/// Maximum total `UiNode` vertex count in one view tree.
pub const UI_VIEW_MAX_NODES: usize = 4096;
/// Maximum total leaf collection items across all containers in one view tree
/// (table headers/cells, list items, key/value pairs, terminal lines, tree nodes,
/// diff warnings, tabs, and canvas ops).
pub const UI_VIEW_MAX_ITEMS: usize = 8192;
/// Maximum columns permitted in a single [`UiNode::Table`].
pub const UI_VIEW_MAX_TABLE_COLUMNS: usize = 64;
/// Maximum total UTF-8 bytes of human-visible text in one view.
pub const UI_VIEW_MAX_TEXT_BYTES: usize = 512 * 1024;
/// Maximum cumulative base64 bytes permitted across all [`UiNode::Image`]
/// payloads in one view.
pub const UI_VIEW_MAX_IMAGE_DATA_BYTES: usize = 2 * 1024 * 1024;
/// Maximum logical width or height for a [`UiNode::Canvas`].
pub const UI_VIEW_MAX_CANVAS_EXTENT: u32 = 2048;
/// Maximum logical area (`width * height`) for a [`UiNode::Canvas`].
pub const UI_VIEW_MAX_CANVAS_AREA: u64 = 2_097_152;
/// Maximum cumulative drawing operations across all [`UiNode::Canvas`] nodes in one view.
pub const UI_VIEW_MAX_CANVAS_OPS: usize = 2048;
/// Maximum cumulative polyline points across all [`UiNode::Canvas`] nodes in one view.
pub const UI_VIEW_MAX_CANVAS_POINTS: usize = 8192;
/// Maximum cumulative text labels across all [`UiNode::Canvas`] nodes in one view.
pub const UI_VIEW_MAX_CANVAS_LABELS: usize = 128;
/// Maximum stroke width (logical pixels) in a [`UiCanvasOp`].
pub const UI_VIEW_MAX_STROKE_WIDTH: f32 = 64.0;
/// Minimum label font size (logical pixels) in a [`UiCanvasOp::Label`].
pub const UI_VIEW_MIN_FONT_SIZE: f32 = 6.0;
/// Maximum label font size (logical pixels) in a [`UiCanvasOp::Label`].
pub const UI_VIEW_MAX_FONT_SIZE: f32 = 96.0;
/// Maximum bytes kept when a failed view degrades to a plain-text fallback.
pub const UI_VIEW_DEGRADED_BYTES: usize = 8 * 1024;
/// Maximum summary bytes kept when degrading.
pub(crate) const DEGRADED_SUMMARY_BYTES: usize = 512;

/// Specific reason a [`UiNode::Canvas`] fails validation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasViolation {
    /// Width or height is zero, exceeds [`UI_VIEW_MAX_CANVAS_EXTENT`], or
    /// `width * height` exceeds [`UI_VIEW_MAX_CANVAS_AREA`].
    InvalidDimensions { width: u32, height: u32 },
    /// Cumulative canvas operations exceeded [`UI_VIEW_MAX_CANVAS_OPS`].
    TooManyOps { limit: usize },
    /// Cumulative polyline points exceeded [`UI_VIEW_MAX_CANVAS_POINTS`].
    TooManyPoints { limit: usize },
    /// Cumulative canvas labels exceeded [`UI_VIEW_MAX_CANVAS_LABELS`].
    TooManyLabels { limit: usize },
    /// An operation contained non-finite, negative, out-of-range, or degenerate geometry.
    InvalidGeometry,
}

impl fmt::Display for CanvasViolation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDimensions { width, height } => {
                write!(f, "invalid canvas dimensions {width}x{height}")
            }
            Self::TooManyOps { limit } => {
                write!(f, "canvas operations exceed limit of {limit}")
            }
            Self::TooManyPoints { limit } => {
                write!(f, "canvas polyline points exceed limit of {limit}")
            }
            Self::TooManyLabels { limit } => {
                write!(f, "canvas labels exceed limit of {limit}")
            }
            Self::InvalidGeometry => write!(f, "canvas operation contains invalid geometry"),
        }
    }
}

/// Why a [`UiView`] exceeds the bounded contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiViewViolation {
    /// The node tree nested past [`UI_VIEW_MAX_DEPTH`].
    TooDeep { depth: usize },
    /// The node tree contained more than [`UI_VIEW_MAX_NODES`] nodes.
    TooManyNodes { limit: usize },
    /// Leaf collection items exceeded [`UI_VIEW_MAX_ITEMS`] or table columns
    /// exceeded [`UI_VIEW_MAX_TABLE_COLUMNS`].
    TooManyItems { limit: usize },
    /// The view carried more than [`UI_VIEW_MAX_TEXT_BYTES`] bytes of text.
    TooMuchText { bytes: usize, limit: usize },
    /// Cumulative image payload bytes exceeded [`UI_VIEW_MAX_IMAGE_DATA_BYTES`].
    TooMuchImageData { bytes: usize, limit: usize },
    /// A [`UiNode::Canvas`] violated dimensions, geometry, or budget limits.
    InvalidCanvas { reason: CanvasViolation },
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
            Self::TooManyItems { limit } => {
                write!(f, "ui view contains more than {limit} items")
            }
            Self::TooMuchText { bytes, limit } => {
                write!(f, "ui view carries {bytes} text bytes, exceeding {limit}")
            }
            Self::TooMuchImageData { bytes, limit } => {
                write!(
                    f,
                    "ui view carries {bytes} image data bytes, exceeding {limit}"
                )
            }
            Self::InvalidCanvas { reason } => write!(f, "ui view canvas invalid: {reason}"),
        }
    }
}

impl std::error::Error for UiViewViolation {}

struct Counter {
    nodes: usize,
    items: usize,
    bytes: usize,
    image_bytes: usize,
    canvas_ops: usize,
    canvas_points: usize,
    canvas_labels: usize,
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

    fn add_items(&mut self, count: usize) -> Result<(), UiViewViolation> {
        self.items = self
            .items
            .checked_add(count)
            .ok_or(UiViewViolation::TooManyItems {
                limit: UI_VIEW_MAX_ITEMS,
            })?;
        if self.items > UI_VIEW_MAX_ITEMS {
            return Err(UiViewViolation::TooManyItems {
                limit: UI_VIEW_MAX_ITEMS,
            });
        }
        Ok(())
    }

    fn add_image_bytes(&mut self, len: usize) -> Result<(), UiViewViolation> {
        self.image_bytes =
            self.image_bytes
                .checked_add(len)
                .ok_or(UiViewViolation::TooMuchImageData {
                    bytes: usize::MAX,
                    limit: UI_VIEW_MAX_IMAGE_DATA_BYTES,
                })?;
        if self.image_bytes > UI_VIEW_MAX_IMAGE_DATA_BYTES {
            return Err(UiViewViolation::TooMuchImageData {
                bytes: self.image_bytes,
                limit: UI_VIEW_MAX_IMAGE_DATA_BYTES,
            });
        }
        Ok(())
    }

    fn add_canvas_ops(&mut self, count: usize) -> Result<(), UiViewViolation> {
        self.canvas_ops =
            self.canvas_ops
                .checked_add(count)
                .ok_or(UiViewViolation::InvalidCanvas {
                    reason: CanvasViolation::TooManyOps {
                        limit: UI_VIEW_MAX_CANVAS_OPS,
                    },
                })?;
        if self.canvas_ops > UI_VIEW_MAX_CANVAS_OPS {
            return Err(UiViewViolation::InvalidCanvas {
                reason: CanvasViolation::TooManyOps {
                    limit: UI_VIEW_MAX_CANVAS_OPS,
                },
            });
        }
        Ok(())
    }

    fn add_canvas_points(&mut self, count: usize) -> Result<(), UiViewViolation> {
        self.canvas_points =
            self.canvas_points
                .checked_add(count)
                .ok_or(UiViewViolation::InvalidCanvas {
                    reason: CanvasViolation::TooManyPoints {
                        limit: UI_VIEW_MAX_CANVAS_POINTS,
                    },
                })?;
        if self.canvas_points > UI_VIEW_MAX_CANVAS_POINTS {
            return Err(UiViewViolation::InvalidCanvas {
                reason: CanvasViolation::TooManyPoints {
                    limit: UI_VIEW_MAX_CANVAS_POINTS,
                },
            });
        }
        Ok(())
    }

    fn add_canvas_label(&mut self) -> Result<(), UiViewViolation> {
        self.canvas_labels += 1;
        if self.canvas_labels > UI_VIEW_MAX_CANVAS_LABELS {
            return Err(UiViewViolation::InvalidCanvas {
                reason: CanvasViolation::TooManyLabels {
                    limit: UI_VIEW_MAX_CANVAS_LABELS,
                },
            });
        }
        Ok(())
    }
}

/// Finite coordinate within a generous guard band around the max canvas extent.
/// Prevents extreme floating-point values from overflowing rasterizer math.
const MAX_COORD_ABS: f32 = 16_384.0;

#[inline]
fn valid_coord(v: f32) -> bool {
    v.is_finite() && v.abs() <= MAX_COORD_ABS
}

#[inline]
fn valid_non_neg_extent(v: f32) -> bool {
    v.is_finite() && (0.0..=MAX_COORD_ABS).contains(&v)
}

#[inline]
fn valid_stroke(stroke: &UiStroke) -> bool {
    stroke.width.is_finite() && stroke.width > 0.0 && stroke.width <= UI_VIEW_MAX_STROKE_WIDTH
}

fn validate_canvas_op(counter: &mut Counter, op: &UiCanvasOp) -> Result<(), UiViewViolation> {
    let invalid = || UiViewViolation::InvalidCanvas {
        reason: CanvasViolation::InvalidGeometry,
    };
    match op {
        UiCanvasOp::Rect {
            x,
            y,
            w,
            h,
            radius,
            fill,
            stroke,
        } => {
            if !valid_coord(*x)
                || !valid_coord(*y)
                || !valid_non_neg_extent(*w)
                || !valid_non_neg_extent(*h)
                || radius.is_some_and(|r| !valid_non_neg_extent(r))
                || stroke.as_ref().is_some_and(|s| !valid_stroke(s))
                || (fill.is_none() && stroke.is_none())
            {
                return Err(invalid());
            }
        }
        UiCanvasOp::Circle {
            cx,
            cy,
            r,
            fill,
            stroke,
        } => {
            if !valid_coord(*cx)
                || !valid_coord(*cy)
                || !r.is_finite()
                || *r <= 0.0
                || *r > MAX_COORD_ABS
                || stroke.as_ref().is_some_and(|s| !valid_stroke(s))
                || (fill.is_none() && stroke.is_none())
            {
                return Err(invalid());
            }
        }
        UiCanvasOp::Line {
            x1,
            y1,
            x2,
            y2,
            stroke,
        } => {
            if !valid_coord(*x1)
                || !valid_coord(*y1)
                || !valid_coord(*x2)
                || !valid_coord(*y2)
                || !valid_stroke(stroke)
            {
                return Err(invalid());
            }
        }
        UiCanvasOp::Polyline {
            points,
            closed,
            fill,
            stroke,
        } => {
            let min_pts = if *closed && fill.is_some() { 3 } else { 2 };
            if points.len() < min_pts
                || (fill.is_none() && stroke.is_none())
                || (!*closed && fill.is_some())
                || stroke.as_ref().is_some_and(|s| !valid_stroke(s))
            {
                return Err(invalid());
            }
            counter.add_canvas_points(points.len())?;
            for p in points {
                if !valid_coord(p.x) || !valid_coord(p.y) {
                    return Err(invalid());
                }
            }
        }
        UiCanvasOp::Label {
            x, y, text, size, ..
        } => {
            if !valid_coord(*x)
                || !valid_coord(*y)
                || size.is_some_and(|s| {
                    !s.is_finite() || !(UI_VIEW_MIN_FONT_SIZE..=UI_VIEW_MAX_FONT_SIZE).contains(&s)
                })
            {
                return Err(invalid());
            }
            counter.add_canvas_label()?;
            counter.text(text)?;
        }
    }
    Ok(())
}

/// Validate a view tree against the bounded contract.
pub(crate) fn validate(view: &UiView) -> Result<(), UiViewViolation> {
    let mut counter = Counter {
        nodes: 0,
        items: 0,
        bytes: 0,
        image_bytes: 0,
        canvas_ops: 0,
        canvas_points: 0,
        canvas_labels: 0,
    };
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
                counter.add_items(tabs.len())?;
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
                counter.add_items(items.len())?;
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
                counter.add_items(warnings.len())?;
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
                counter.add_items(lines.len())?;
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
                if columns.len() > UI_VIEW_MAX_TABLE_COLUMNS {
                    return Err(UiViewViolation::TooManyItems {
                        limit: UI_VIEW_MAX_TABLE_COLUMNS,
                    });
                }
                counter.add_items(columns.len())?;
                for col in columns {
                    counter.text(col)?;
                }
                for row in rows {
                    if row.len() > UI_VIEW_MAX_TABLE_COLUMNS {
                        return Err(UiViewViolation::TooManyItems {
                            limit: UI_VIEW_MAX_TABLE_COLUMNS,
                        });
                    }
                    counter.add_items(row.len())?;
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
                    counter.add_items(1)?;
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
                counter.add_items(items.len())?;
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
                if let Some(data) = data {
                    counter.add_image_bytes(data.len())?;
                }
            }
            UiNode::Progress { id, message, .. } => {
                counter.text(id)?;
                counter.text(message)?;
            }
            UiNode::Canvas {
                id,
                width,
                height,
                title,
                description,
                ops,
            } => {
                counter.text(id)?;
                let area = u64::from(*width) * u64::from(*height);
                if *width == 0
                    || *height == 0
                    || *width > UI_VIEW_MAX_CANVAS_EXTENT
                    || *height > UI_VIEW_MAX_CANVAS_EXTENT
                    || area > UI_VIEW_MAX_CANVAS_AREA
                {
                    return Err(UiViewViolation::InvalidCanvas {
                        reason: CanvasViolation::InvalidDimensions {
                            width: *width,
                            height: *height,
                        },
                    });
                }
                if let Some(t) = title {
                    counter.text(t)?;
                }
                if let Some(d) = description {
                    counter.text(d)?;
                }
                counter.add_items(ops.len())?;
                counter.add_canvas_ops(ops.len())?;
                for op in ops {
                    validate_canvas_op(&mut counter, op)?;
                }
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
