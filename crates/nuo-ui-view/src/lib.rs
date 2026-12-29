//! Declarative, client-agnostic plugin UI presentation contract ([ADR-0021]).
//!
//! A Tool Plugin may optionally emit a [`UiView`] alongside its model-facing
//! observation text. Both `nuo-cli` (TUI) and `nuo-desktop` (Optics native GPU)
//! render any [`UiView`] through a single universal primitive interpreter,
//! eliminating per-tool client hardcoding and WebView runtimes.
//!
//! When a tool omits a [`UiView`], clients automatically render their
//! universal fallback template (tool name, status, arguments, raw output).
//!
//! This crate is pure data: it depends only on `serde` and knows nothing about
//! clients, terminal capabilities, themes, or rendering.

mod canvas;
mod contract;
pub use canvas::{UiCanvas, UiCanvasOp, UiColor, UiPoint, UiStroke, UiSurfaceRole, UiTextAlign};
pub use contract::{ToolUi, valid_contract, valid_extension_id};
mod display;
mod fixtures;
mod node;
mod primitives;
mod validate;
mod view;

pub use display::{ToolDisplaySpec, prettify_tool_name, sanitize_single_line};
pub use fixtures::{CONFORMANCE_FIXTURES, LINK_LIST_FIXTURE};
pub use node::{StackDirection, UiNode};
pub use primitives::{
    PatchOp, ShellStream, ShellTermination, UiIntent, UiKeyValue, UiListItem, UiTab,
    UiTerminalLine, UiTone, UiTreeNode,
};
pub use validate::{
    CanvasViolation, UI_VIEW_DEGRADED_BYTES, UI_VIEW_MAX_CANVAS_AREA, UI_VIEW_MAX_CANVAS_EXTENT,
    UI_VIEW_MAX_CANVAS_LABELS, UI_VIEW_MAX_CANVAS_OPS, UI_VIEW_MAX_CANVAS_POINTS,
    UI_VIEW_MAX_DEPTH, UI_VIEW_MAX_FONT_SIZE, UI_VIEW_MAX_IMAGE_DATA_BYTES, UI_VIEW_MAX_ITEMS,
    UI_VIEW_MAX_NODES, UI_VIEW_MAX_STROKE_WIDTH, UI_VIEW_MAX_TABLE_COLUMNS, UI_VIEW_MAX_TEXT_BYTES,
    UI_VIEW_MIN_FONT_SIZE, UiViewViolation, bounded_fallback,
};
pub use view::{UI_VIEW_SCHEMA_VERSION, UiView};

pub(crate) fn is_false(value: &bool) -> bool {
    !*value
}

#[cfg(test)]
mod tests;
