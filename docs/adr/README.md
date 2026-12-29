# Architecture Decision Records (`nuo-lib`)

See [ADR-0029](0029-local-retrieval-contract.md) for the local retrieval contract and [ADR-0028](0028-bounded-ui-view-contract-and-conformance.md) for the UI contract.

| ID | Title | Status | Date |
| :--- | :--- | :--- | :--- |
| [ADR-0001](0001-provider-semantics-live-in-provider-plugins.md) | Provider semantics live in provider plugins | Accepted | 2026-12-03 |
| [ADR-0002](0002-systemd-socket-activation.md) | The local control plane is supervisor-owned: systemd and launchd socket activation | Accepted | 2026-12-04 |
| [ADR-0003](0003-role-cognition-is-declared-not-implemented.md) | Role cognition is declared, not implemented | Accepted | 2026-12-05 |
| [ADR-0004](0004-server-owned-provider-catalog-and-usage-abi.md) | Server-owned provider catalog and usage ABI | Accepted | 2026-12-05 |
| [ADR-0005](0005-wire-adapters-are-one-crate.md) | Wire adapters are one crate (amended by ADR-0014 → `nuo-model-adapters`) | Accepted | 2026-12-05 |
| [ADR-0006](0006-plain-kernel-external-tools-and-declarative-roles.md) | Plain kernel, external tools, and declarative roles | Accepted | 2026-12-05 |
| [ADR-0007](0007-two-code-carrying-plugin-kinds-roles-are-data-mcp-is-user-config.md) | Two plugin kinds carry code, a role is data, and MCP is the user's configuration | Accepted | 2026-12-06 |
| [ADR-0008](0008-the-plugin-abi-is-one-compiled-crate.md) | The plugin ABI is one compiled crate: typed hooks, one guest SDK, verified inventory | Accepted | 2026-12-06 |
| [ADR-0009](0009-sandbox-budgets-scale-with-the-calls-input.md) | Sandbox budgets scale with the call's input and are calibrated by measurement | Accepted | 2026-12-06 |
| [ADR-0010](0010-plugin-changes-apply-by-explicit-reload-and-the-plugins-scene-is-a-reading.md) | Plugin changes apply by explicit reload and the plugins scene is a reading | Accepted | 2026-12-07 |
| [ADR-0011](0011-session-free-control-plane-plugin-lifecycle.md) | Session-free control-plane plugin lifecycle | Accepted | 2026-12-07 |
| [ADR-0012](0012-pure-library-workspace-and-runtime-client-boundaries.md) | Pure library workspace and runtime/client boundaries (`nuo-lib`) | Accepted | 2026-12-08 (updated 2026-12-13) |
| [ADR-0013](0013-package-release-boundaries.md) | Package release boundaries in the shared Rust workspace | Accepted | 2026-12-08 |
| [ADR-0014](0014-client-wire-and-model-adapter-ownership.md) | Ownership of the client wire contract (`nuo-wire`) and model adapters (`nuo-model-adapters`) | Accepted | 2026-12-08 (updated 2026-12-13) |
| [ADR-0015](0015-provider-owned-rate-cards.md) | Provider-owned rate cards and dispatch-time accounting | Accepted | 2026-12-08 |
| [ADR-0016](0016-native-tool-execution-and-admission.md) | Native tool execution and admission | Accepted | 2026-12-10 |
| [ADR-0017](0017-host-lifecycle-and-client-diagnostics.md) | Host lifecycle and client diagnostics (Wire 48; amended by ADR-0025) | Accepted | 2026-12-12 |
| [ADR-0018](0018-plugin-host-is-the-single-library-boundary.md) | `nuo-plugin-host` is the single library boundary for plugin loading, lifecycle, and authoring | Accepted | 2026-12-17 |
| [ADR-0019](0019-plugin-and-tool-crate-consolidation.md) | Two plugin crates and one tool contract crate (plus its proc-macro) | Accepted | 2026-12-18 |
| [ADR-0020](0020-public-surface-and-protocol-tool-inversion.md) | Public library surface vs internal crates, `nuo-protocol` as the sole bottom layer, and wire/ACP consolidation | Accepted | 2026-12-17 |
| [ADR-0021](0021-declarative-plugin-ui-view-protocol.md) | Declarative plugin UI view protocol (`UiView`) and client-agnostic tool presentation | Accepted | 2026-12-18 |
| [ADR-0022](0022-wire-consumers.md) | Application-owned Wire consumers and host primitives | Accepted | 2026-12-20 |
| [ADR-0023](0023-wire-routing.md) | Explicit Wire routing and subscription ownership | Accepted | 2026-12-20 |
| [ADR-0024](0024-library-boundary.md) | Contracts, SDKs and host primitives | Accepted | 2026-12-20 |
| [ADR-0025](0025-deployment-lifecycle-belongs-to-installation-scripts.md) | Deployment lifecycle belongs to installation scripts and the OS supervisor | Accepted | 2026-12-20 |
| [ADR-0026](0026-plugin-owned-configuration.md) | Plugin-owned configuration: schema-driven settings, platform-owned storage | Accepted | 2026-12-27 |
| [ADR-0027](0027-flow-control-is-backpressure.md) | A slow consumer is backpressure, never a link failure | Accepted | 2026-12-21 |
| [ADR-0028](0028-bounded-ui-view-contract-and-conformance.md) | Bounded UiView contract, presentation crate separation, and cross-client conformance | Accepted | 2026-12-28 |
| [ADR-0029](0029-local-retrieval-contract.md) | Local retrieval through admitted tool plugins | Accepted | 2026-12-24 |
| [ADR-0030](0030-server-and-client-plugins.md) | Server and client plugin ownership | Accepted | 2026-12-24 |
| [ADR-0031](0031-role-and-spawn-catalog.md) | Shared role model and spawn catalog | Accepted | 2026-12-24 |
| [ADR-0032](0032-agent-definitions.md) | Agent definitions and delegation relations | Accepted | 2026-12-25 |
| [ADR-0033](0033-extension-naming.md) | Separate repository names from extension identity | Proposed | 2026-12-25 |
| [ADR-0034](0034-extension-metadata.md) | Shared extension package metadata | Accepted | 2026-12-25 |
| [ADR-0035](0035-extension-provides.md) | Describe extensions through provides | Accepted | 2026-12-25 |
| [ADR-0036](0036-extension-member-binding.md) | Bind extension members at activation | Accepted | 2026-12-25 |
| [ADR-0037](0037-delegated-tools-and-workflow-data.md) | Delegated read tools and structured workflow results | Accepted | 2026-12-26 |
| [ADR-0038](0038-durable-workflow-decisions.md) | Durable workflow decisions and effect receipts | Accepted | 2026-12-26 |
| [ADR-0039](0039-bounded-canvas-and-declarative-stage-contract.md) | Bounded Canvas primitive, complete container budgets, and declarative stage contract | Accepted | 2026-12-29 |
| [ADR-0040](0040-canvas-tool-and-designer-role.md) | Canvas tool extension (`canvas`) and declarative designer role (`designer`) | Accepted | 2026-12-29 |
| [ADR-0041](0041-marketplace-package-ownership.md) | Marketplace package ownership and reviewed installation | Accepted | 2026-12-29 |
