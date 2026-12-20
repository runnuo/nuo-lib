---
id: ADR-0012
title: "Pure library workspace: nuo-runtime embeddable host and nuo-client extraction"
status: accepted
date: 2026-12-08
scope: [nuo-lib, nuo-runtime, nuo-client, nuo-host, nuo-protocol]
superseded_by: null
negative_knowledge: true
---

# 0012. Pure library workspace: `nuo-runtime` embeddable host and `nuo-client` extraction

> Current workspace and dependency decisions are in [ADR-0024](0024-library-boundary.md).

- Status: Accepted (updated 2026-12-13)
- Date: 2026-12-08

---

## Context and Problem Statement

When extracting all reusable Rust crates from `nuo-server` and `nuo-cli` into `nuo-lib`, two concrete architectural gaps had to be resolved cleanly without carrying legacy baggage:

1. **Package name collision and process assumptions in the runtime crate**: The former `crates/nuo-server` crate built both a library and the `nuo-server` binary. With `nuo-server` now an independent binary repository, the library crate must have a non-colliding, host-neutral name (`nuo-runtime`) and expose a first-class in-process embedding API (`EmbeddedRuntime`) that does not assume CLI flags, `SIGTERM`/`SIGINT` ownership, or systemd/launchd `LISTEN_FDS`.
2. **Client transport trapped inside `nuo-cli`**: Discovery, UDS/TCP/WS dialing, authentication, readiness probing, `attach`, `control`, `monitor`, and `remote` logic lived in `nuo-cli/crates/nuo-cli/src/transport/` with 4 direct `crate::` references (`build_info::BUILD_VERSION` and `dev_env::current().diagnostic_label()`). Desktop and future mobile clients need the exact same transport without depending on `nuo-cli`.
3. **Drifted `nuo-host` copies**: `nuo-server`'s `nuo-host` had `LocalListener::from_std` (systemd socket activation) while `nuo-cli`'s copy had `Paths::role_mcp_file`.

## Architectural Decisions

1. **Rename the runtime composition crate to `nuo-runtime` (pure `lib`, zero `[[bin]]`).**
   `crates/nuo-runtime` is the host-agnostic application core. It owns `composition/`, `runtime/`, `handlers/`, `transport/`, `product/`, `api.rs`, and the new `embedded.rs` facade.
2. **Expose `nuo_runtime::api::EmbeddedRuntime` for in-process hosts (e.g., `nuo-desktop`).**
   - `EmbeddedRuntime::start(EmbeddedConfig) -> Result<EmbeddedHandle, String>` boots a complete Nuo runtime singleton on the caller's Tokio runtime with an injected `Arc<dyn UiBridge>`, optional loopback TCP bind (default `127.0.0.1:0`, zero port conflict), optional owner-only local IPC endpoint (required by ADR-0017 for plugin management RPCs), and explicit auth token or generated bearer token.
   - `EmbeddedHandle` exposes `ws_url()`, `token()`, `port()`, `local_endpoint()`, `server_info()`, `shutdown_gate()`, and `shutdown()`.
   - Never installs OS signal handlers or reads `LISTEN_FDS`; the embedding host owns the process lifecycle.
3. **Extract `crates/nuo-client` as a pure, host-agnostic client library.**
   - Owns discovery, UDS/WS dialing, readiness probing, `attach`, `control`, `monitor`, `remote`, and `lifecycle`.
   - Shares the default server port and `NUO_PORT` resolution with `nuo-runtime` via `nuo-host` (`DEFAULT_SERVER_PORT` / `env_default_port`).
4. **Unify `crates/nuo-host` and `crates/nuo-model-adapters` into single sources of truth.**
   Merges OS primitives (`LocalListener::from_std`, `Paths`, default port resolution) into `nuo-lib/crates/nuo-host`, and consolidates vendor wire adapters (`anthropic`, `google`, `openai`) and standard catalog parsers (`catalog`) into `nuo-lib/crates/nuo-model-adapters` (ADR-0005 / ADR-0014).

### Normative Invariants Established

- **[INV-LIB-01] `nuo-lib` ships zero binaries.** No `[[bin]]` target may be declared in any workspace member of `nuo-lib`.
- **[INV-LIB-02] `nuo-runtime` is host-lifecycle neutral.** `EmbeddedRuntime` never claims process signals or supervisor FDs; `nuo-server` owns signal/activation glue.
- **[INV-LIB-03] `nuo-client` has zero runtime/engine/persistence dependencies.** Client crates depend only on contracts (`nuo-protocol`, `nuo-host`, `netune`, etc.), never on `nuo-agent`, `nuo-persistence`, or `nuo-runtime`.
- **[INV-LIB-04] Single `nuo-host` SSOT.** OS path, IPC, lock, and process primitives live exclusively in `nuo-lib/crates/nuo-host`.

## Consequences & Trade-offs

- **Positive**: Desktop apps can embed the exact same runtime (same plugins, context engine, security ledger, persistence) in ~5 lines of Rust, or connect to an existing daemon via `nuo-client`, using the exact same Wire protocol.
- **Trade-off**: Callers of the former `nuo_server::*` library path update imports once to `nuo_runtime::*` (clean break).

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Keep the library crate named `nuo-server` inside `nuo-lib` (rejected)
Causes a Cargo package name collision when the `nuo-server` binary repository depends on `nuo-lib`, forcing awkward package renaming in every manifest.

### Alternative B — Let `nuo-desktop` call `nuo-agent` internals directly instead of Wire API (rejected)
Splits UI state management into two code paths (direct Rust calls for local mode vs Wire API for remote/daemon mode) and breaks seamless switching between embedded, local daemon, and remote server modes.
