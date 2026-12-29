# ADR-0040: Canvas Tool Extension (`canvas`) and Declarative Designer Role (`designer`)

- **Status:** Accepted
- **Date:** 2026-12-29
- **Related:** [ADR-0006](0006-plain-kernel-external-tools-and-declarative-roles.md), [ADR-0007](0007-two-code-carrying-plugin-kinds-roles-are-data-mcp-is-user-config.md), [ADR-0021](0021-declarative-plugin-ui-view-protocol.md), [ADR-0028](0028-bounded-ui-view-contract-and-conformance.md), [ADR-0032](0032-agent-definitions.md), [ADR-0033](0033-extension-naming.md), [ADR-0039](0039-bounded-canvas-and-declarative-stage-contract.md)

## Context

[ADR-0039](0039-bounded-canvas-and-declarative-stage-contract.md) introduced `UiNode::Canvas`, a bounded, theme-aware 2D vector scene primitive that graphical hosts render natively over Optics without embedding a WebView or browser runtime, while terminal hosts render deterministic summaries.

Two gaps remained before agents could use this rendering stage productively for visual communication and product design:

1. **Semantic gap for LLMs.** Models excel at authoring compact semantic DSLs (such as Mermaid) and declarative layout trees (rows, columns, cards, buttons, token swatches, charts), but raw coordinate authoring (`UiCanvasOp`) is brittle for non-trivial graphs and UI layouts—leading to overlapping boxes, crossing edges, and misaligned text.
2. **Role composition gap.** Visual design work (information architecture, user flows, low/mid-fidelity wireframes, design-system token boards, visual specifications, and workspace SVG exports) benefits from a dedicated declarative agent role that combines visual creation tools with workspace file authoring, without coupling diagramming tools exclusively to that role.

Concurrently, the legacy `code-query` extension and `BuiltinTool::CodeQuery` enum variant have been retired in favor of the standard workspace inspection surface (`find_files`, `search_text`, `read`), keeping the built-in tool vocabulary lean.

## Decision

### 1. Decoupled Native Canvas Tool Extension (`nuo-ext-canvas`, package ID `canvas`)

We ship a standalone, pure-Rust stdio v2 tool plugin (`nuo-tool-canvas`, binary `bin/nuo-tool-canvas`) with zero browser, WebView, or Node.js dependencies. Because it is an independent tool package, any role (`designer`, `developer`, `operator`, or custom roles) can depend on it.

Internally, every visual generator compiles into a single deterministic **Scene IR** (logical dimensions, title, description, semantic/explicit vector shapes, and positioned labels). Two lossless emitters project that IR:

1. **`UiNode::Canvas` emitter (`ToolOutput::View`)** — emits theme-adaptive `UiColor::Tone` and `UiColor::Surface` primitives (plus explicit `UiColor::Rgba` where color fidelity matters, such as design-system swatches), enforces all [ADR-0039](0039-bounded-canvas-and-declarative-stage-contract.md) bounds (`UI_VIEW_MAX_CANVAS_*`), validates every view with `UiView::validate()` before emission, and returns a concise structured text summary for the model and TUI clients.
2. **Standalone SVG emitter** — compiles the exact same Scene IR into clean, standards-compliant SVG 1.1 supporting `auto` (`prefers-color-scheme` CSS custom properties), `light`, and `dark` palettes, guaranteeing 1:1 visual parity between inline chat previews and persisted files.

### 2. Least-Privilege Tool Surface Inside `canvas`

To avoid permission fatigue during iterative visual ideation while preserving workspace authorization and rollback guarantees for file writes, `canvas` exposes three focused tools:

| Tool | Risk Profile | Effect Class | Scope Rule | Purpose |
| :--- | :--- | :--- | :--- | :--- |
| `render_mermaid` | `ReadOnly` | `None` | `None` | Parse and deterministically lay out Mermaid diagrams (`flowchart`/`graph`, `sequenceDiagram`, `stateDiagram`, `erDiagram`, `classDiagram`, `mindmap`, `quadrantChart`) onto `UiNode::Canvas`. |
| `render_design` | `ReadOnly` | `None` | `None` | Compile declarative `wireframe` (recursive Flex UI layout), `board` (color palettes, typography scale, spacing/radius tokens, component states), `chart` (bar, line, scatter, donut), and `vector` (freeform 2D geometric primitives + coordinate grid) specifications onto `UiNode::Canvas` with strict `deny_unknown_fields` validation. |
| `export_svg` | `IdempotentMutation` | `FileBytes` | `PathArg("path", Write, scope_gated=true)` | Compile any `mermaid` or `design` specification directly to a confined workspace `.svg` file with pure `preview()` diff support and inline `UiNode::Canvas` confirmation. |

All three tools declare `ToolDisplaySpec` metadata (`category = "canvas"`, `default_expanded = true`) so graphical clients display rendered visuals inline without tool-name hardcoding.

### 3. Pure-Data Declarative Designer Role (`nuo-ext-designer`, package ID `designer`)

Following [ADR-0007](0007-two-code-carrying-plugin-kinds-roles-are-data-mcp-is-user-config.md) and [ADR-0032](0032-agent-definitions.md), `designer` is a pure-data schema v5 role (`agent.toml` + `prompt.md`, no executable code):

- **Identity & scope:** Product & UI/UX Designer focused on information architecture, user journeys, interactive wireframes, design-system tokens, visual review, and actionable engineering handoffs.
- **Dependencies:** `tools = ["filesystem", "web", "canvas"]`, workspace-bound (`workspace = "bound"`), confined (`confined = true`), with project-scoped hybrid memory (`scope = "project"`, `write = "turn"`).
- **Honest capability boundary:** `canvas` covers vector diagrams, UI wireframes, design boards, data charts, and SVG deliverables natively offline. Photorealistic imagery, raster illustrations, or photographic asset generation remain out of scope for `canvas` and can be attached later via external image-generation tools emitting `UiNode::Image` onto the same Desktop stage.

## Consequences

- **Zero host coupling:** `nuo-server`, `nuo-cli`, and `nuo-desktop` add zero tool-specific rendering branches; all presentation flows through `ToolOutput::View` + `UiNode::Canvas` + `ToolDisplaySpec`.
- **Fast, safe rendering:** Typical diagrams and wireframes stay under Desktop's Fast Vector Track threshold (`<= 128` vector ops), while denser boards automatically isolate to Desktop's off-thread CPU raster track.
- **Reproducible deliverables:** Exporting SVG from the shared Scene IR eliminates drift between what the user inspects inline and what gets saved into the repository.
- **Clean built-in vocabulary:** Removing `BuiltinTool::CodeQuery` and retiring `code-query` simplifies protocol scopes, subagent profiles, context prompts, and catalog maintenance.
