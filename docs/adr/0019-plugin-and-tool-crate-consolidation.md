---
id: ADR-0019
title: "Two plugin crates and one tool contract crate (plus its proc-macro)"
status: accepted
date: 2026-12-18
scope: [nuo-lib, nuo-plugin-sdk, nuo-plugin-host, nuo-tool, nuo-tool-derive]
superseded_by: null
negative_knowledge: true
---

# 0019. Two plugin crates and one tool contract crate (plus its proc-macro)

- Status: Accepted
- Date: 2026-12-18
- Amends: ADR-0008, ADR-0013, ADR-0016, ADR-0018

---

## Context

The plugin and tool surfaces had accumulated crate boundaries that did not
correspond to independently consumed artifacts:

- The former `nuo-plugin-abi` crate was consumed only by `nuo-plugin-sdk`; the host used its own
  `nuo-protocol`/sandbox DTOs, so the second guest crate was bookkeeping.
- The former `nuo-plugin-wasm` crate was consumed only by `nuo-plugin-host`; splitting the
  `wasmi` sandbox into a second host crate forced cross-crate re-exports for no
  independent consumer.
- The former `nuo-tool-plugin-host` crate was a 391-line process runtime consumed only by the
  four `tools/*` binaries and the authoring template, while its wire contract
  already lived in `nuo-tool::plugin_protocol`.
- `nuo-tool-derive` must remain separate because Cargo requires proc-macro
  crates to be their own target.

These extra crates did not provide isolation or independent release units; they
only added manifest/lock churn and public names to keep aligned.

## Decision

The boundaries are the consumers' boundaries:

| Surface | Crates | Ownership |
| :--- | :--- | :--- |
| Provider Plugin guest | `nuo-plugin-sdk` (`abi` module) | versioned hook payloads, export macros, guest host-call bindings, native mock host |
| Plugin host | `nuo-plugin-host` | package lifecycle/admission, provider hooks + provider WASM sandbox (`::wasm`), role helpers, Tool Plugin mount (`::tool`), authoring |
| Tool contract | `nuo-tool` | `Tool` trait, validation, built-ins, stdio v2 wire contract, and optional `plugin-runtime` feature with the process runtime |
| Tool derive | `nuo-tool-derive` | `ToolArgs` / `ToolSchema` proc macros (Cargo-required separate crate) |

- **Deleted the former ABI crate**: its contents are now `nuo_plugin_sdk::abi` and
  re-exported at the SDK root; all provider guests already depend only on
  `nuo-plugin-sdk`.
- **Deleted the former WASM sandbox crate**: the provider sandbox is now
  `nuo_plugin_host::wasm`, the sole consumer's module.
- **Deleted the former tool plugin host crate**: its runtime is now
  `nuo_tool::plugin_runtime`, behind the `plugin-runtime` feature so ordinary
  `nuo-tool` consumers do not compile a Tokio runtime. The stdio wire contract
  module is named `nuo_tool::plugin_protocol` (not `plugin_host`) to avoid
  colliding with the `nuo-plugin-host` host crate.

## Invariants

- **[INV-CRATE-01] One crate per independently consumed boundary**: a new crate
  requires at least two independent consumers or a Cargo-required boundary such
  as a proc-macro crate.
- **[INV-CRATE-02] Plugin guest and host are separate by construction**:
  `nuo-plugin-sdk` remains `no_std`-friendly guest code with no host dependencies;
  `nuo-plugin-host` owns every host-side plugin responsibility.

## Consequences

- Positive: plugin system = 2 crates (`sdk`, `host`); tool contract = 1 crate
  plus the mandatory proc-macro; no wrapper crates in workspace manifests.
- Trade-off: `nuo-plugin-host` now owns the sandbox modules directly, and
  `nuo-tool` carries an optional runtime feature. Both are explicit code
  organization choices rather than separate crates.
