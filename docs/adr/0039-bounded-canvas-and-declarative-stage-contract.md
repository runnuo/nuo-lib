---
id: ADR-0039
title: "Bounded Canvas primitive, complete container budgets, and declarative stage contract"
status: accepted
date: 2026-12-29
scope: [nuo-lib, nuo-ui-view, nuo-protocol, nuo-tool-sdk, nuo-cli, nuo-desktop, tools]
amends: [ADR-0021, ADR-0028]
superseded_by: null
negative_knowledge: true
---

# 0039. Bounded Canvas primitive, complete container budgets, and declarative stage contract

- Status: Accepted
- Date: 2026-12-29
- Amends: [ADR-0021](0021-declarative-plugin-ui-view-protocol.md), [ADR-0028](0028-bounded-ui-view-contract-and-conformance.md)
- Preserves: [ADR-0030](0030-server-and-client-plugins.md) (no client-side plugin code execution)

---

## Context and Problem Statement

ADR-0021 and ADR-0028 established `nuo-ui-view` as the pure-data, bounded presentation contract shared by Tool Plugins, `nuo-cli`, and `nuo-desktop`. Two structural gaps remained:

1. **Incomplete structural bounds in `nuo-ui-view::validate`.**
   - `counter.nodes` counted `UiNode` vertices (`UI_VIEW_MAX_NODES = 4096`) and visible UTF-8 bytes (`UI_VIEW_MAX_TEXT_BYTES = 512 KiB`), but did not count leaf collection items inside `Table` cells, `List` items, `KeyValue` pairs, `Terminal` lines, `Tree` nodes, or `Diff` warnings. A hostile or buggy plugin could emit a single `UiNode::Table` containing hundreds of thousands of empty cells, passing validation while exhausting client layout memory or UI frame arenas.
   - `UI_VIEW_MAX_IMAGE_DATA_BYTES` (2 MiB) was checked per `UiNode::Image` rather than cumulatively across the entire view, and reported its violation under `UiViewViolation::TooMuchText`.
2. **No declarative vector graphics surface for custom tool visuals.**
   - ADR-0021 explicitly deferred vector `Canvas` primitives until the read-only presentation foundation matured.
   - Tools needing custom visual output (charts, sparklines, flamegraphs, dependency diagrams, heatmaps, spatial overlays) had no toolkit-agnostic primitive and were forced either to flatten output to text/tables or to pre-rasterize theme-blind PNGs.

## Architectural Decisions

### 1. Complete, bypass-free structural budget contract

Every `UiView` is validated in one iterative, allocation-light pass before rendering or persistence. In addition to `UI_VIEW_MAX_DEPTH` (32), `UI_VIEW_MAX_NODES` (4096), and `UI_VIEW_MAX_TEXT_BYTES` (512 KiB), the contract now enforces:

- **Cumulative leaf items**: `UI_VIEW_MAX_ITEMS = 8192` across all `KeyValue` pairs, `Terminal` lines, `Table` headers and cells, `Tree` nodes, `List` items, `Diff` warnings, `Tabs` entries, and `Canvas` operations.
- **Table width ceiling**: `UI_VIEW_MAX_TABLE_COLUMNS = 64` (counting both declared header columns and the widest row).
- **Cumulative image payload budget**: `UI_VIEW_MAX_IMAGE_DATA_BYTES = 2 MiB` summed across every `UiNode::Image` in the view, reported as a dedicated `UiViewViolation::TooMuchImageData`.
- **Canvas budgets**:
  - Logical extent: `1..=2048` per axis (`UI_VIEW_MAX_CANVAS_EXTENT = 2048`) and `width * height <= 2_097_152` (`UI_VIEW_MAX_CANVAS_AREA`).
  - Cumulative drawing ops across all `Canvas` nodes in a view: `UI_VIEW_MAX_CANVAS_OPS = 2048`.
  - Cumulative polyline vertices across all `Canvas` nodes in a view: `UI_VIEW_MAX_CANVAS_POINTS = 8192`.
  - Cumulative canvas text labels across all `Canvas` nodes in a view: `UI_VIEW_MAX_CANVAS_LABELS = 128`.
  - Strict finiteness and range checks on every coordinate, corner radius, stroke width (`0.0..=64.0`), and label font size (`6.0..=96.0`).

`UiView::visit_text_mut` traverses iteratively within the same depth and item budgets and visits `Canvas` titles, descriptions, and label texts so secret scrubbing covers every human-visible string.

### 2. Pure-data, theme-aware `UiNode::Canvas` primitive

`UiNode` gains an additive `Canvas { id, canvas: UiCanvas }` variant (`"type": "canvas"`), keeping `UI_VIEW_SCHEMA_VERSION = 1`:

- Older clients deserialize `"type": "canvas"` into `UiNode::Unknown` and degrade cleanly to `UiView.fallback` (`[INV-UIVIEW-02]`).
- `UiCanvas` carries logical `width` and `height`, optional accessible `title` and `description`, and an ordered list of pure-data `UiCanvasOp` instructions.
- **Theme-aware color vocabulary (`UiColor`)**:
  - `Tone { tone: UiTone, alpha: u8 }` — resolves from the host's semantic palette (adapts automatically to Light/Dark themes).
  - `Surface { role: UiSurfaceRole, alpha: u8 }` — resolves to host surface roles (`Base`, `Panel`, `Border`, `Code`).
  - `Rgba { r, g, b, a }` — explicit straight sRGB color for data scales, heatmaps, or swatches.
- **Minimal, deterministic-cost op set (`UiCanvasOp`)**:
  - `Rect { x, y, w, h, radius, fill, stroke }`
  - `Circle { cx, cy, r, fill, stroke }`
  - `Line { x1, y1, x2, y2, stroke }`
  - `Polyline { points, closed, fill, stroke }` — straight segments only ($O(N)$ vertex cost; smooth curves are sampled explicitly by the producer within the point budget).
  - `Label { x, y, text, size, color, align, mono }` — positioned short annotation text rendered natively by graphical hosts and summarized by terminal hosts.

### 3. Clear ownership between Tool, Contract, and Host Stage

| Owner | Responsibility |
| --- | --- |
| Tool Plugin | Computes domain visuals in its own process and emits pure-data `UiView` (including `Image` and `Canvas`) plus mandatory `fallback` text. |
| `nuo-ui-view` | Pure-data schema, complete deterministic validation, secret-scrubbing traversal, and cross-client conformance fixtures. Zero rendering or toolkit dependencies. |
| `nuo-cli` (TUI) | Renders `UiNode::Canvas` as a structured accessible summary (dimensions, title, description, key labels) without failing sibling nodes. |
| `nuo-desktop` (GUI) | Owns the rendering stage, scheduling, caching, off-thread rasterization, GPU budgets, and per-scope fault isolation (Desktop ADR-0011). |

## Alternatives Evaluated and Rejected (Negative Knowledge)

### Alternative A — Transmit serialized `optics_gfx_display_list` bytes from Tool Plugins
- **Why considered**: Optics already specifies a binary `DisplayList` codec (Optics ADR-0157).
- **Why rejected**:
  1. Couples Nuo's persistent transcript format and Tool SDK to Optics's pre-1.0 binary wire format.
  2. Unusable by `nuo-cli` and breaks historical readability across toolkit upgrades.
  3. Exposes GPU DoS surfaces directly to untrusted plugins: cubic Bézier curve flattening can amplify a single path segment up to 16,384 spans, nested `save_layer` calls hit Vulkan's 4-layer limit and fail whole-frame snapshots, and heavy shaders/contours share the Desktop's primary GPU queue.

### Alternative B — Include cubic Bézier paths, `save_layer`, or affine matrix stacks in `UiCanvasOp`
- **Why considered**: Closer parity with full SVG / Canvas2D.
- **Why rejected**: Introduces nonlinear tessellation cost, transient offscreen render-pass exhaustion, and extreme scale transforms that complicate host-side cost bounding. Straight `Polyline` + `Rect` + `Circle` + `Line` + `Label` covers charts, diagrams, flamegraphs, timelines, and heatmaps with strictly linear, predictable cost.

### Alternative C — Host a client-side WASM UI runtime inside Desktop
- **Why considered**: Enables 60fps local-state interactive tool widgets.
- **Why rejected / deferred**: Tool Plugins already execute arbitrary code in their own server-side process when producing a result and can emit `Canvas` or `Image` data directly. Adding a client-side WASM runtime introduces a second plugin ABI, permission surface, and memory/fuel lifecycle without a proven interactive workload. If a future workload genuinely requires local frame-by-frame interaction, it can plug into Desktop's isolated stage boundary defined in Desktop ADR-0011.

## Consequences

- Hostile or malformed views can no longer bypass bounds via empty table cells, huge lists/trees, or repeated image payloads.
- Tool Plugins gain first-class, theme-aware custom 2D vector presentation across Desktop and graceful structured summaries in CLI, with zero client-side code execution.
- `nuo-ui-view` stays dependency-light (`serde` only) and `Eq`-compatible across `Message` and transcript persistence.
- `CONFORMANCE_FIXTURES` expands to cover `UiNode::Canvas` so CLI and Desktop verify parity automatically.
