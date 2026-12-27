# ADR-0037 · Delegated read tools and structured workflow results

Accepted 2026-12-26. Extends [ADR-0031](0031-role-and-spawn-catalog.md) and
[ADR-0036](0036-extension-member-binding.md).

## Problem and decision criteria

A tool with a new name could run in an agent thread but disappeared when
the same agent was delegated. A successful deterministic workflow call
flattened typed data to display text. Adding each business tool to a global
list would require a core release per integration. Trusting a self-declared
read flag would let a new package silently expand existing task grants.

A portable extension must work in a conversation and a schedule. The same
manifest, grants and resolved implementation must have the same meaning
regardless of which client was attached, including when no client is present.
Validation must be possible without executing a native plugin. Only a live
host can determine actual availability.

## Decisions

| Concern | Decision and rationale |
| --- | --- |
| Delegation | Preserve baseline read capabilities. Add exact per-agent, per-package and per-call grants. Require an explicit versioned binding and a separate agent request. A parent can narrow the result at any time. |
| Data | Keep presentation text and producer JSON separate. Transfer bounded JSON by value on ABI 4. A missing field, JSON null, excess data and a failed call have distinct representations. |
| Verification | Share request validation across case verification, preview and both execution paths. Diagnose declaration errors offline, missing grants at setup and effective tool unavailability against a live parent. Recheck at dispatch. |
| Client support | Project execution metadata and readiness through the shared protocol. Render ordinary workflow reports in existing clients. Keep raw tool data out of the client control protocol. |
| Compatibility | Keep existing ABI 2 and 3 event shapes and opt into ABI 4 at both ends. Optional review fields keep older peers usable. Reject unknown delegation fields and malformed grants. |

## Ownership

* `nuo-protocol` owns the agent declaration, grant grammar, catalog projection,
  canonical names, tool payload and owner-facing observations.
* `nuo-tool-sdk` resolves a concrete implementation and checks the descriptor
  against the inspected permission ceiling. Only the mounting host can vouch
  for provenance. Native code runs with the operator account's privileges
  ([ADR-0016](0016-native-tool-execution-and-admission.md)).
* `nuo-app-sdk` owns bounded artifacts, guest ABI, receipt construction and
  action constraints. It takes a tool-name predicate so a guest build needs
  neither a platform runtime nor the host's dependency graph.
* The agent engine checks the current parent, model, child eligibility and
  exact implementation instance. The host owns configuration, package
  inspection, digest admission, cancellation, live refresh and persistence.
  The host must never manufacture a tool grant during setup.
* Clients present the shared contract. Neither a desktop button nor a CLI
  option authorizes a call. An operator's workflow choice has no effect on
  the tool permission set.

## Scope decisions for the other proposals

Each proposal is judged by whether a real consumer needs it, whether existing
interfaces suffice, and whether authority and recovery semantics are defined.

| Proposal | Decision | What would justify a separate contract |
| --- | --- | --- |
| Binary artifacts and dataset references | Keep existing media and UI handling. ABI 4 gives no file, URI or blob resolution rights. | A consumer that needs cross-step data larger than the inline limit. Specify ownership, expiry, per-read scope checks, retention and deletion first. |
| Writes, approval, retry and compensation | Leave deterministic tools read-only. A choice is meaningful only in its live interaction. | A provider that can bind approval to the exact parameters and revision, reconcile ambiguous results and enforce durable idempotency. |
| Events, sleep and background waits | Retain bounded cycles, checkpoints, latest signals and change keys. They suit periodic verification. | A per-item consumer needs a durable inbox, cursors, deduplication and restart semantics. A background approval needs authenticated resumption and expiry. |
| Nested workflows | Keep the existing WASM decision loop and batch. They already express branching and aggregation. | Reusing a separately deployed workflow requires pinned revisions, cycle prevention and shared accounting across the call tree. |
| Model selection per step | Keep the parent route. Selecting a model does not authorize sending data to a different provider. | Explicit authorized routes with price, context, tool support, privacy and fallback checks. |
| Memory, retrieval and reranking | Keep local automatic readers and explicit tool calls. Remote automatic retrieval transmits user context. | A separate opt-in contract must define consent, isolation between users, deletion, budgets and provenance. |
| Agent policy WASM | Retain host execution and existing hooks. Arbitrary per-turn callbacks introduce additional observation and control privileges. | An independently tested policy needs bounded typed inputs and outputs, deterministic failure behavior and a host veto. |
| Untrusted native tools | No claim of isolation. Keep digest admission for trusted binaries. | A sandbox or broker with equivalent file, process and network enforcement across supported operating systems is necessary before accepting untrusted code. |
| New UI primitives and realtime audio | Reuse existing views, forms and live questions. No client-specific plugin code. | Interactive mutations need authenticated commands. Duplex media needs negotiated codecs, flow control, cancellation, capture consent and an actual streaming client. |

The [portable contract and examples](../reference/delegated-tools.md)
specify authoring, rollout, tests and rollback.
