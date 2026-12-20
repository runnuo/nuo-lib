---
id: ADR-0018
title: "nuo-plugin-host is the single library boundary for plugin loading, lifecycle, and authoring"
status: accepted
date: 2026-12-17
scope: [nuo-lib, nuo-plugin-host, nuo-runtime, nuo-server]
superseded_by: null
negative_knowledge: true
---

# 0018. `nuo-plugin-host` is the single library boundary for plugin loading, lifecycle, and authoring

- Status: Accepted
- Date: 2026-12-17
- Builds on: [ADR-0007](0007-two-code-carrying-plugin-kinds-roles-are-data-mcp-is-user-config.md), [ADR-0008](0008-the-plugin-abi-is-one-compiled-crate.md), [ADR-0011](0011-session-free-control-plane-plugin-lifecycle.md), [ADR-0012](0012-pure-library-workspace-and-runtime-client-boundaries.md)

---

## Context and Problem Statement

Plugin support was split across `nuo-persistence` (package scan, digest,
Admission ledger), the provider WASM sandbox, `nuo-plugin-cli` (pack/install/
lifecycle), `nuo-runtime::composition` (provider hooks, role activation), and
`nuo-server` (authoring templates and `plugin init/test` dispatch). All pieces
were technically inside the ecosystem, but a future monolithic application built
directly on `nuo-lib` had no single dependency that answered "how do I load,
admit, execute, package, or author a plugin?" — and two reusable command
implementations still lived in the `nuo-server` binary.

The crate name `nuo-plugin-cli` also described an adapter rather than the domain:
its public API is the package lifecycle service used by the control plane, not a
command-line client.

## Architectural Decisions

1. **`nuo-plugin-host` is the one plugin-host library boundary.**
   - `provider_plugins` / `roles`: package discovery, deterministic digest, and
     Admission (re-exported from `nuo-persistence` where the trust ledger lives).
   - `provider`: provider-spec sync, OAuth registration, catalog/usage hooks,
     the data-plane WASM pipeline, and offline hook testing.
   - `role`: role package admission and effective confinement posture.
   - `tool`: native stdio v2 Tool Plugin mounting, descriptor policy adapters,
     admission re-checks, and execution/preview bridging.
   - `lifecycle`: validate, pack, staged install, uninstall, approve, revoke,
     inventory, and the session-free control-plane lifecycle service.
   - `author`: scaffold templates and offline package tests.
2. **Delete `nuo-plugin-cli`.** The old package-lifecycle module moves into
   `nuo-plugin-host::lifecycle`; no compatibility shim remains.
3. **`nuo-server` owns only process/product adapters.** Its `plugin`
   subcommands and distribution-install flags dispatch to `nuo-plugin-host`;
   plugin templates and authoring code live in the library.
4. **`nuo-runtime` consumes `nuo-plugin-host`**, not the sandbox internals or
   `nuo-persistence` plugin registries directly. Runtime keeps only engine
   composition (applying a role profile to an `Agent`, session lifecycle), so
   the provider/package host can be reused without pulling in `nuo-agent`.

### Normative Invariants Established

- **[INV-PLUG-08] One plugin-host boundary.** Hosts depend on
  `nuo-plugin-host` for plugin package loading, lifecycle, admission, sandbox
  bridges, and authoring; `nuo-server` contains no plugin implementation.
- **[INV-PLUG-09] Embedded hosts reuse the same service.** An application built
  on `nuo-lib` receives the same plugin discovery, admission, lifecycle, and
  hook execution as `nuo-server`; there is no daemon-only plugin path.

## Consequences & Trade-offs

- **Positive**: one dependency and one documented surface for every host; server
  authoring logic becomes testable in the library workspace; future embedded or
  monolithic apps do not reconstruct plugin wiring from four crates.
- **Trade-off**: `nuo-plugin-host` depends on `nuo-provider` and owns the
  provider WASM sandbox (`::wasm`); dependency direction must stay acyclic
  (`protocol -> persistence -> plugin-host -> runtime -> server`), enforced by
  Cargo.

## Discarded Alternatives

- **Keep `nuo-plugin-cli` as a facade over `nuo-plugin-host`** (rejected):
  leaves two public names for one domain and a compatibility layer nobody needs.
- **Move authoring into `nuo-runtime`** (rejected): makes plugin authoring depend
  on the full engine/session runtime and prevents standalone tooling or a
  lighter monolithic host from using it.
