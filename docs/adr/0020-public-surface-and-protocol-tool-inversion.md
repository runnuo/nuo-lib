---
id: ADR-0020
title: "Lean flat workspace: scenario-agnostic libraries, protocol/tool inversion, and 19-to-12 crate consolidation"
status: accepted
date: 2026-12-17
scope: [nuo-lib, nuo-protocol, nuo-tool-sdk, nuo-host, nuo-client, nuo-provider, nuo-runtime, nuo-server, nuo-cli, nuo-desktop, tools]
superseded_by: null
negative_knowledge: true
---

# 0020. Lean flat workspace: scenario-agnostic libraries, protocol/tool inversion, and 19-to-12 crate consolidation

> Current workspace and dependency decisions are in [ADR-0024](0024-library-boundary.md).


- Status: Accepted
- Date: 2026-12-17
- Amends: ADR-0012, ADR-0014, ADR-0018, ADR-0019

---

## Context

An ecosystem-wide audit of all 19 crates in `nuo-lib` against actual cross-repository consumers (`nuo-server`, `nuo-cli`, `nuo-desktop`, `tools`, `providers`) uncovered four structural defects:

1. **Inverted bottom layer (`nuo-protocol` depended on `nuo-tool-sdk`)**:
   `nuo-tool-sdk` had grown into a kitchen-sink bottom crate containing domain types (`Message`, `Role`, `TokenUsage`, `TodoList`, `CommandCatalog`, `SkillsConfig`, `TrajectoryGuardConfig`, `Tokenizer`, `Envelope`, `AgentNotice`, `PermissionRequest`, `UserQuestionRequest`, `SubagentEvent`, `VFS`, `DocumentExtractor`, `ImageNormalizer`). Frontends (`nuo-cli`, `nuo-view`, `nuo-desktop`) and storage/host crates (`nuo-host`, `nuo-persistence`, `nuo-provider`) were forced to depend on `nuo-tool-sdk`.
2. **Host-specific code leaked into `nuo-lib`**:
   - `nuo-test-support` was an E2E test harness consumed solely by `nuo-server/tests/e2e/`.
   - `nuo-client::dev_env` was CLI-specific dev-sandbox isolation dragged into `nuo-client` solely for a single diagnostic string.
   - `nuo-host` unconditionally linked `pdf-extract` (`lopdf`, used only by `tools/fs`), `image`, `notify`, and `opener` (used only by `nuo-cli`), forcing every host binary to compile a PDF parser.
3. **Over-split single-consumer crates**:
   - `nuo-wire` (498 LOC) was only the Wire 48 envelope/codec over `nuo-protocol`.
   - `nuo-inference-wire` (1,153 LOC) had zero external consumers outside `nuo-lib`.
   - `nuo-acp` (4,597 LOC) and `nuo-plugin-host` (3,722 LOC) were consumed only by `nuo-runtime`.
   - `nuo-model-adapters` (17.5k LOC) and `nuo-model-routing` (4.2k LOC) fragmented a single model-provider pipeline across three crates with zero direct external consumers.
4. **Misleading boundaries around `nuo-persistence`**:
   Doc comments still claimed frontends depended on `nuo-persistence`, while in reality only `nuo-runtime` owns it (and `nuo-server` called two one-liners).

## Decision

Keep `nuo-lib/crates/` **completely flat** (Cargo does not enforce visibility on nested `internal/` directories, and flat layout is standard Rust practice) and consolidate from **19 crates down to 12**:

1. **Make `nuo-protocol` the sole zero-`nuo-*` bottom domain layer.**
   - Move all pure domain vocabulary out of `nuo-tool-sdk` into `nuo-protocol`, absorb `nuo-inference-wire` into `nuo_protocol::inference`, and absorb `nuo-wire` into `nuo_protocol::wire` behind the optional `wire` feature.
   - Invert the edge: `nuo-tool-sdk` depends on `nuo-protocol` (never the reverse) and owns `tool_registry`, `DynamicToolSink`, `ToolPolicyExt`, and `SubAgentProfileExt`.
   - Frontends (`nuo-cli`, `nuo-view`, `nuo-desktop`) and host/storage layers (`nuo-host`, `nuo-persistence`) drop `nuo-tool-sdk` completely.

2. **Evict host-specific code from `nuo-lib` and slim down `nuo-host`.**
   - Relocate `nuo-test-support` into `nuo-server/tests/e2e/support/`.
   - Relocate `nuo-client::dev_env` into `nuo-cli`; `nuo_client::transport::lifecycle::diagnose_server` now accepts the caller's sandbox label as a parameter.
   - Relocate `nuo-host::document` (and `pdf-extract` + PDF test fixtures) into `tools/fs`, and `nuo-host::opener` into `nuo-cli`.
   - Feature-gate `nuo-host::image` (`image`) and `nuo-host::fs_watcher` (`fs-watcher`) alongside `clipboard`, so default `nuo-host` links zero PDF, image, clipboard, or watcher crates.

3. **Consolidate single-consumer runtime & model crates.**
   - Absorb `nuo-acp` → `nuo_runtime::acp` and `nuo-plugin-host` → `nuo_runtime::plugin_host`.
   - Absorb `nuo-model-adapters` → `nuo_provider::adapters` and `nuo-model-routing` → `nuo_provider::routing`.
   - Route `nuo-server`'s plugin authoring commands, `flush_connection_usage()`, and `configured_local_auth()` through `nuo_runtime::api`, leaving `nuo-server` with zero production dependencies on `nuo-persistence`.

4. **Final flat 12-crate topology (`nuo-lib/crates/`)**:
   - **Public cross-repo libraries (6 + proc-macro)**:
     `nuo-protocol`, `nuo-tool-sdk` (+ `nuo-tool-macros`), `nuo-provider-sdk`, `nuo-host`, `nuo-client`, `nuo-runtime`.
   - **Runtime-internal crates kept for compile isolation / manifest invariants (5)**:
     `nuo-security` (sync-only `[INV-SEC-12]`), `nuo-persistence` (`libsqlite3-sys` isolation + DAG guard), `nuo-provider` (contracts + adapters + routing), `nuo-agent` (ReAct engine), `nuo-provider-fixtures` (test-only WASM fixtures).

## Invariants

- **[INV-CRATE-03] `nuo-protocol` is the sole zero-`nuo-*` domain root**: `nuo-protocol` never depends on `nuo-tool-sdk` or any other `nuo-*` crate.
- **[INV-CRATE-04] Frontends never depend on `nuo-tool-sdk` or runtime-internal crates**: `nuo-cli`, `nuo-view`, and `nuo-desktop` consume only public libraries (`nuo-protocol`, `nuo-client`, `nuo-host`, plus `nuo-runtime` for embedded desktop).
- **[INV-CRATE-05] Host-specific code lives in its host**: E2E harnesses, CLI dev-sandbox policy, browser openers, and tool-specific parsers (`pdf-extract`) live in their owning host/tool repository, never in `nuo-lib`.
- **[INV-CRATE-06] Flat workspace layout**: all `nuo-lib` crates live flat under `crates/`; public vs internal boundaries are enforced by `nuo-runtime::api` encapsulation and dependency discipline, not nested directories.
