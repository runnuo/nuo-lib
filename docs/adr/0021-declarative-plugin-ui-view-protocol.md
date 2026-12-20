---
id: ADR-0021
title: "Declarative plugin UI view protocol (UiView) and client-agnostic tool presentation"
status: accepted
date: 2026-12-18
scope: [nuo-protocol, nuo-tool-sdk, nuo-agent, nuo-cli, nuo-desktop, tools]
superseded_by: null
negative_knowledge: true
---

# 0021. Declarative plugin UI view protocol (`UiView`) and client-agnostic tool presentation

- Status: Accepted
- Date: 2026-12-18
- Builds on: [ADR-0006](0006-plain-kernel-external-tools-and-declarative-roles.md), [ADR-0007](0007-two-code-carrying-plugin-kinds-roles-are-data-mcp-is-user-config.md), [ADR-0016](0016-native-tool-execution-and-admission.md), [ADR-0020](0020-public-surface-and-protocol-tool-inversion.md)

---

## Context and Problem Statement

Before this decision, tool presentation across Nuo's frontends suffered from three structural defects:

1. **Client-side tool-name hardcoding**: `nuo-cli` (`nuo-view`) maintained a hardcoded presenter registry mapping specific tool names (`execute_command`, `edit_text`, `write_file`, `read`, `search_text`, `find_files`, `read_url`, `search_web`, etc.) to bespoke renderers. Any third-party Tool Plugin was relegated to a raw text fallback unless the client itself was modified and re-released.
2. **Closed domain enum in `nuo-protocol`**: `ToolOutput` accumulated 14 concrete tool-specific variants (`Shell`, `Code`, `Listing`, `Matches`, `Patch`, `WebSearch`, `WebArticle`, etc.), coupling protocol evolution to individual tool shapes.
3. **Lossy history & broken Desktop parity**: `nuo-desktop` discarded `ToolOutput` entirely on `ToolResult`, rendering every tool as flat monospace `args` / `out` text. Furthermore, `Message` did not persist structured presentation, so reloading a thread forced `nuo-cli` to reconstruct diffs and listings by re-parsing flattened text.

At the same time, Nuo ships two fundamentally different native clients (`nuo-cli` on `graticule-canvas` TUI, `nuo-desktop` on `optics-ui` native GPU) and intentionally excludes embedded browser/WebView runtimes.

## Architectural Decisions

1. **Model observation and human presentation are orthogonal.**
   - A tool always produces a model-facing observation (`ToolOutput::to_text()`).
   - A Tool Plugin may **optionally** produce a pure-data, declarative [`UiView`] (`nuo_protocol::ui_view`) describing how humans should inspect the output.
   - If a tool omits `UiView`, every client automatically renders its **universal fallback template** (tool name, status, arguments, raw output).
2. **One pure-data `UiView` schema serves both CLI (TUI) and Desktop (GUI).**
   - `nuo-protocol::ui_view` defines a small, orthogonal set of semantic primitives:
     - Layout: `Stack` (`Row` / `Column`), `Section` (collapsible), `Tabs`
     - Content: `Text`, `Markdown`, `Badge`, `KeyValue`, `Code`, `Diff`, `Terminal`, `Table`, `Tree`, `List`
     - Forward compatibility: `#[serde(other)] Unknown`
   - Every `UiView` carries a `version`, optional `summary` (for collapsed tool headers), optional `default_expanded`, mandatory plain-text `fallback`, and `root: UiNode`.
   - Every node carries a stable `id` so retained/immediate-mode clients can preserve ephemeral UI state (collapse, scroll, focus) across refreshes.
3. **Clients never hardcode per-tool styles.**
   - `nuo-desktop` and `nuo-cli` each implement **one** universal `UiView` renderer plus **one** universal fallback template.
   - Tool plugins (first-party or third-party) gain first-class rich rendering across both CLI and Desktop by emitting `ToolOutput::View { text, view, failed }` (or via `ToolOutput::to_ui_view()` for legacy/engine-typed variants like `Shell` and `Patch`).
   - Provider Plugins and Role Plugins do **not** declare custom UI: Providers expose standardized metadata rendered uniformly by hosts; Roles remain pure data (ADR-0007).
4. **Durable presentation persistence.**
   - `Message` (`Role::Tool`) persists optional `ui_view: Option<UiView>` in transcript JSON (`#[serde(default, skip_serializing_if = "Option::is_none")]`).
   - Reopening a historical thread renders the exact persisted `UiView` even if the producing plugin has since been upgraded or uninstalled, eliminating text re-parsing hacks.

### Normative Invariants Established

- **[INV-UIVIEW-01] Clients are tool-agnostic**: `nuo-desktop` contains zero tool-name presentation switches; `nuo-cli` renders any tool carrying `UiView` through the universal `UiView` renderer rather than tool-name dispatch.
- **[INV-UIVIEW-02] Fallback is mandatory and forward-compatible**: unknown `UiNode` variants deserialize cleanly to `UiNode::Unknown` and degrade to `UiView.fallback` without failing wire framing or transcript loading.
- **[INV-UIVIEW-03] No client-side plugin code execution**: plugins emit pure data (`UiView`) over the existing Wire / stdio v2 boundary; neither `nuo-cli` nor `nuo-desktop` loads WebViews or dynamic UI libraries.

## Consequences & Trade-offs

- **Positive**:
  - One declarative view serves both TUI (`nuo-view`) and native GPU GUI (`optics-ui`) with zero WebView overhead and strict sandbox isolation.
  - First-party and third-party Tool Plugins have identical presentation power.
  - Historical transcripts preserve rich tool views losslessly without depending on installed plugins.
  - Underlying UI stacks (`graticule`, `optics`) remain free to evolve pre-1.0 without breaking any plugin ABI.
- **Negative & Incurred Costs**:
  - Rich interactive UIs beyond the declarative primitive set (e.g. arbitrary third-party React pages or 60fps local-state editors) are intentionally out of scope for Phase 1.
  - Interactive business panels (`Button`/`Form` actions) and vector `Canvas` draw lists are deferred to follow-up protocol extensions once the read-only presentation foundation is proven.

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Embed a WebView in `nuo-desktop` for plugin UI (rejected)
- **Why considered**: unrestricted HTML/JS/CSS expressiveness for third-party plugins.
- **Why rejected**: violates `nuo-desktop`'s pure-native `optics` architecture, explodes binary/memory footprint, breaks Wayland compositing simplicity, forces plugin authors to maintain separate TUI and Web UIs, and widens the client-side attack surface.

### Alternative B — Keep expanding `ToolOutput` enum + per-tool client presenters (rejected)
- **Why considered**: incremental path of least resistance.
- **Why rejected**: couples `nuo-protocol`, `nuo-cli`, and `nuo-desktop` releases to every new tool; third-party tools can never achieve first-class presentation.

### Alternative C — Expose `optics` C/Rust ABI directly to plugins (rejected)
- **Why considered**: zero-overhead native widgets for Desktop plugins.
- **Why rejected**: `optics` is pre-1.0 with no ABI stability guarantee, Rust has no stable ABI, dynamic loading destroys sandbox isolation, and `nuo-cli` cannot execute `optics` UI code.
