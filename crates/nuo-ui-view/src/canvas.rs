//! Pure-data, theme-aware 2D vector canvas primitives ([ADR-0039]).
//!
//! Deliberately decoupled from any graphics toolkit ABI: produces deterministic,
//! linear-cost geometry (`Rect`, `Circle`, `Line`, `Polyline`, `Label`) that
//! graphical hosts render natively or off-thread and terminal hosts summarize.

use serde::{Deserialize, Serialize};

use crate::is_false;
use crate::node::UiNode;
use crate::primitives::UiTone;

/// Canonical IEEE-754 bit pattern for sound `PartialEq`/`Eq` on finite scalars.
/// Normalizes `-0.0` to `+0.0` and collapses all NaNs into one canonical tag.
#[inline]
fn canonical_f32_bits(value: f32) -> u32 {
    if value == 0.0 {
        0
    } else if value.is_nan() {
        f32::NAN.to_bits()
    } else {
        value.to_bits()
    }
}

#[inline]
fn eq_f32(a: f32, b: f32) -> bool {
    canonical_f32_bits(a) == canonical_f32_bits(b)
}

#[inline]
fn eq_opt_f32(a: Option<f32>, b: Option<f32>) -> bool {
    match (a, b) {
        (Some(x), Some(y)) => eq_f32(x, y),
        (None, None) => true,
        _ => false,
    }
}

fn default_alpha() -> u8 {
    255
}

fn is_opaque_alpha(alpha: &u8) -> bool {
    *alpha == 255
}

/// Host-theme surface role for canvas backgrounds, panels, and chrome.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiSurfaceRole {
    #[default]
    Base,
    Panel,
    Border,
    Code,
}

/// Theme-aware or explicit sRGB color for [`UiCanvasOp`] fills, strokes, and labels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum UiColor {
    /// Resolve from the host theme's semantic tone (adapts to Light/Dark themes).
    Tone {
        tone: UiTone,
        #[serde(default = "default_alpha", skip_serializing_if = "is_opaque_alpha")]
        alpha: u8,
    },
    /// Resolve from the host theme's surface tokens.
    Surface {
        role: UiSurfaceRole,
        #[serde(default = "default_alpha", skip_serializing_if = "is_opaque_alpha")]
        alpha: u8,
    },
    /// Explicit straight sRGB RGBA color (0..=255 per channel).
    Rgba { r: u8, g: u8, b: u8, a: u8 },
}

impl Default for UiColor {
    fn default() -> Self {
        Self::tone(UiTone::Default)
    }
}

impl UiColor {
    pub const fn tone(tone: UiTone) -> Self {
        Self::Tone { tone, alpha: 255 }
    }

    pub const fn tone_alpha(tone: UiTone, alpha: u8) -> Self {
        Self::Tone { tone, alpha }
    }

    pub const fn surface(role: UiSurfaceRole) -> Self {
        Self::Surface { role, alpha: 255 }
    }

    pub const fn surface_alpha(role: UiSurfaceRole, alpha: u8) -> Self {
        Self::Surface { role, alpha }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self::Rgba { r, g, b, a: 255 }
    }

    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self::Rgba { r, g, b, a }
    }
}

/// 2D point in canvas logical coordinates (`(0, 0)` at top-left).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct UiPoint {
    pub x: f32,
    pub y: f32,
}

impl UiPoint {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

impl PartialEq for UiPoint {
    fn eq(&self, other: &Self) -> bool {
        eq_f32(self.x, other.x) && eq_f32(self.y, other.y)
    }
}

impl Eq for UiPoint {}

/// Stroke color and logical width (`0.0..=64.0`).
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct UiStroke {
    pub color: UiColor,
    pub width: f32,
}

impl UiStroke {
    pub const fn new(color: UiColor, width: f32) -> Self {
        Self { color, width }
    }
}

impl PartialEq for UiStroke {
    fn eq(&self, other: &Self) -> bool {
        self.color == other.color && eq_f32(self.width, other.width)
    }
}

impl Eq for UiStroke {}

/// Horizontal alignment of a [`UiCanvasOp::Label`] relative to its anchor `x`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UiTextAlign {
    #[default]
    Start,
    Center,
    End,
}

fn is_default_align(align: &UiTextAlign) -> bool {
    *align == UiTextAlign::Start
}

/// Minimal, deterministic-cost 2D drawing operation inside [`UiNode::Canvas`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum UiCanvasOp {
    /// Axis-aligned rectangle with optional uniform corner radius.
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<UiColor>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stroke: Option<UiStroke>,
    },
    /// Circle defined by center `(cx, cy)` and radius `r`.
    Circle {
        cx: f32,
        cy: f32,
        r: f32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<UiColor>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stroke: Option<UiStroke>,
    },
    /// Straight line segment from `(x1, y1)` to `(x2, y2)`.
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke: UiStroke,
    },
    /// Open polyline or closed polygon of straight segments ($O(N)$ vertex cost).
    Polyline {
        points: Vec<UiPoint>,
        #[serde(default, skip_serializing_if = "is_false")]
        closed: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        fill: Option<UiColor>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stroke: Option<UiStroke>,
    },
    /// Positioned text annotation rendered natively by the host and summarized in TUI.
    Label {
        x: f32,
        y: f32,
        text: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        size: Option<f32>,
        #[serde(default)]
        color: UiColor,
        #[serde(default, skip_serializing_if = "is_default_align")]
        align: UiTextAlign,
        #[serde(default, skip_serializing_if = "is_false")]
        mono: bool,
    },
}

impl PartialEq for UiCanvasOp {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Rect {
                    x,
                    y,
                    w,
                    h,
                    radius,
                    fill,
                    stroke,
                },
                Self::Rect {
                    x: ox,
                    y: oy,
                    w: ow,
                    h: oh,
                    radius: oradius,
                    fill: ofill,
                    stroke: ostroke,
                },
            ) => {
                eq_f32(*x, *ox)
                    && eq_f32(*y, *oy)
                    && eq_f32(*w, *ow)
                    && eq_f32(*h, *oh)
                    && eq_opt_f32(*radius, *oradius)
                    && fill == ofill
                    && stroke == ostroke
            }
            (
                Self::Circle {
                    cx,
                    cy,
                    r,
                    fill,
                    stroke,
                },
                Self::Circle {
                    cx: ocx,
                    cy: ocy,
                    r: or,
                    fill: ofill,
                    stroke: ostroke,
                },
            ) => {
                eq_f32(*cx, *ocx)
                    && eq_f32(*cy, *ocy)
                    && eq_f32(*r, *or)
                    && fill == ofill
                    && stroke == ostroke
            }
            (
                Self::Line {
                    x1,
                    y1,
                    x2,
                    y2,
                    stroke,
                },
                Self::Line {
                    x1: ox1,
                    y1: oy1,
                    x2: ox2,
                    y2: oy2,
                    stroke: ostroke,
                },
            ) => {
                eq_f32(*x1, *ox1)
                    && eq_f32(*y1, *oy1)
                    && eq_f32(*x2, *ox2)
                    && eq_f32(*y2, *oy2)
                    && stroke == ostroke
            }
            (
                Self::Polyline {
                    points,
                    closed,
                    fill,
                    stroke,
                },
                Self::Polyline {
                    points: opoints,
                    closed: oclosed,
                    fill: ofill,
                    stroke: ostroke,
                },
            ) => points == opoints && closed == oclosed && fill == ofill && stroke == ostroke,
            (
                Self::Label {
                    x,
                    y,
                    text,
                    size,
                    color,
                    align,
                    mono,
                },
                Self::Label {
                    x: ox,
                    y: oy,
                    text: otext,
                    size: osize,
                    color: ocolor,
                    align: oalign,
                    mono: omono,
                },
            ) => {
                eq_f32(*x, *ox)
                    && eq_f32(*y, *oy)
                    && text == otext
                    && eq_opt_f32(*size, *osize)
                    && color == ocolor
                    && align == oalign
                    && mono == omono
            }
            _ => false,
        }
    }
}

impl Eq for UiCanvasOp {}

impl UiCanvasOp {
    pub fn rect(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        fill: Option<UiColor>,
        stroke: Option<UiStroke>,
    ) -> Self {
        Self::Rect {
            x,
            y,
            w,
            h,
            radius: None,
            fill,
            stroke,
        }
    }

    pub fn rrect(
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        fill: Option<UiColor>,
        stroke: Option<UiStroke>,
    ) -> Self {
        Self::Rect {
            x,
            y,
            w,
            h,
            radius: Some(radius),
            fill,
            stroke,
        }
    }

    pub fn circle(
        cx: f32,
        cy: f32,
        r: f32,
        fill: Option<UiColor>,
        stroke: Option<UiStroke>,
    ) -> Self {
        Self::Circle {
            cx,
            cy,
            r,
            fill,
            stroke,
        }
    }

    pub fn line(x1: f32, y1: f32, x2: f32, y2: f32, stroke: UiStroke) -> Self {
        Self::Line {
            x1,
            y1,
            x2,
            y2,
            stroke,
        }
    }

    pub fn polyline(points: Vec<UiPoint>, stroke: UiStroke) -> Self {
        Self::Polyline {
            points,
            closed: false,
            fill: None,
            stroke: Some(stroke),
        }
    }

    pub fn polygon(points: Vec<UiPoint>, fill: Option<UiColor>, stroke: Option<UiStroke>) -> Self {
        Self::Polyline {
            points,
            closed: true,
            fill,
            stroke,
        }
    }

    pub fn label(x: f32, y: f32, text: impl Into<String>, color: UiColor) -> Self {
        Self::Label {
            x,
            y,
            text: text.into(),
            size: None,
            color,
            align: UiTextAlign::Start,
            mono: false,
        }
    }
}

/// Ergonomic builder for constructing a [`UiNode::Canvas`] value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UiCanvas {
    pub width: u32,
    pub height: u32,
    pub title: Option<String>,
    pub description: Option<String>,
    pub ops: Vec<UiCanvasOp>,
}

impl UiCanvas {
    pub fn new(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            title: None,
            description: None,
            ops: Vec::new(),
        }
    }

    #[must_use]
    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        let text = title.into();
        if !text.is_empty() {
            self.title = Some(text);
        }
        self
    }

    #[must_use]
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        let text = description.into();
        if !text.is_empty() {
            self.description = Some(text);
        }
        self
    }

    #[must_use]
    pub fn with_ops(mut self, ops: Vec<UiCanvasOp>) -> Self {
        self.ops = ops;
        self
    }

    pub fn push(&mut self, op: UiCanvasOp) -> &mut Self {
        self.ops.push(op);
        self
    }

    pub fn into_node(self, id: impl Into<String>) -> UiNode {
        UiNode::Canvas {
            id: id.into(),
            width: self.width,
            height: self.height,
            title: self.title,
            description: self.description,
            ops: self.ops,
        }
    }
}
