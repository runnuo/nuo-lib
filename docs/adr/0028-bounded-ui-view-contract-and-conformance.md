---
id: ADR-0028
title: "Bounded UiView contract, presentation crate separation, and cross-client conformance"
status: accepted
date: 2026-12-28
scope: [nuo-lib, nuo-protocol, nuo-ui-view, nuo-cli, nuo-desktop, nuo-agent]
superseded_by: null
negative_knowledge: true
---

# 0028. Bounded UiView contract, presentation crate separation, and cross-client conformance

- Status: Accepted
- [ADR-0030](0030-server-and-client-plugins.md) retires the CLI presenter exception. Both clients consume the semantic tree directly.
- [ADR-0039](0039-bounded-canvas-and-declarative-stage-contract.md) adds cumulative leaf-item, table-column, cumulative-image, and `UiNode::Canvas` budgets.
- Date: 2026-12-28
- Builds on: [ADR-0021](0021-declarative-plugin-ui-view-protocol.md), [ADR-0024](0024-library-boundary.md)

## Context

ADR-0021 introduced `UiView` as the declarative, client-agnostic presentation
contract. Three production gaps remained:

1. The schema lived inside `nuo-protocol`, so presentation changes were coupled
   to the wire/runtime vocabulary crate, and the type was not usable by clients
   without pulling the full protocol.
2. Untrusted Tool Plugins could send unbounded trees, unbounded text, or deeply
   nested nodes. Both the TUI and Desktop renderers traversed recursively, so a
   malformed view could overflow the stack or bloat transcripts.
3. There was no shared conformance corpus; each client could drift silently.

## Decision

1. **`nuo-ui-view` is the presentation contract crate.** It is pure data, depends
   only on `serde`, and owns `UiView`, `UiNode`, semantic tones, terminal/diff
   value types (`ShellStream`, `ShellTermination`, `PatchOp`), schema version,
   and validation. `nuo-protocol` depends on it; `nuo-tool-sdk` re-exports it.
   Clients depend on it directly rather than receiving presentation types
   through the protocol root.
2. **Bounded contract.** Every view must satisfy:
   - depth ≤ `UI_VIEW_MAX_DEPTH` (32)
   - nodes ≤ `UI_VIEW_MAX_NODES` (4096)
   - visible text bytes ≤ `UI_VIEW_MAX_TEXT_BYTES` (512 KiB)
   Violations are reported as `UiViewViolation`. `UiView::into_bounded` degrades
   an over-limit view to a one-node text view with its fallback capped to
   `UI_VIEW_DEGRADED_BYTES` (8 KiB), preserving `failed`.
3. **Every boundary enforces the bound:**
   - `Message::with_ui_view` / transcript persistence stores only bounded views.
   - `ToolOutput::to_ui_view` bounds its projection.
   - TUI and Desktop validate before rendering and degrade to the capped
     fallback; TUI model ingestion bounds structured results.
   - `visit_text_mut` traverses iteratively depth-and-node bounded so secret
     scrubbing cannot be turned into a stack/CPU attack.
4. **Clients render by data, not by tool name.** The TUI's renderer selection is
   derived from the structured payload (`result_kind`), never from the tool
   name. Presenters own only collapsed-summary metadata and default disclosure.
   `ask_user` and `todo` emit declarative views; question/checklist bespoke
   renderers and legacy text/argument fallbacks are removed.
5. **Cross-client conformance.** `nuo_ui_view::CONFORMANCE_FIXTURES` is the
   shared corpus covering every primitive plus an unknown future node. Both
   TUI and Desktop tests must render every fixture and degrade unknown nodes to
   `fallback`.

## Consequences

- Presentation schema evolution is isolated in one dependency-light crate.
- Malformed or hostile plugin views can no longer overflow renderer stacks or
  inflate transcripts; over-limit views degrade visibly and safely.
- Clients share one test corpus, so primitive coverage cannot drift silently.
- Typed `ToolOutput` variants remain semantic tool payloads (model-facing
  observation plus structured projection); they are no longer a presentation
  dispatch key in clients.
