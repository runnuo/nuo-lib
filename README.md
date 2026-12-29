# Nuo Shared Libraries (`nuo-lib`)

[English](README.md) | [简体中文](README.zh.md)

Pure shared Rust library workspace for the Runnuo ecosystem: no binaries, no UI, and no deployment manifests. Host and plugin repositories consume this workspace via path dependencies or published releases; shared contracts are maintained in a single place here.

The Rust toolchain version is pinned in `rust-toolchain.toml`. Architecture decision records live in `docs/adr/`.

[Layered testing and local verification](docs/dev/guides/local-verification.md) · [AI scenario acceptance and cross-platform reports](conformance/README.md)

## Layers and crates

Shared agent business logic lives in the sibling `nuo-agent` workspace. Applications choose model adapters on demand; depending directly on the protocol does not pull in model clients.

### Public shared libraries

| Layer | Crate | Responsibility |
| --- | --- | --- |
| Domain & wire protocol | `nuo-protocol` | Core domain models, events, policy vocabulary, model wire vocabulary (`::inference`), and optional Wire 54 codec (`wire` feature) with no dependencies on other `nuo-*` crates |
| Tool SDK | `nuo-tool-sdk` | `Tool` trait, argument derive macro (`#[derive(ToolArgs)]`, provided by companion `nuo-tool-macros`), JSON Schema validation, stdio v2 protocol, optional `plugin-runtime`, and tool registry |
| Model wire | `nuo-model-wire` | Request encoding, response parsing, and HTTP streaming transport for OpenAI, Anthropic, and Google |
| App SDK | `nuo-app-sdk` | [Application events, actions, and WASM export contract](docs/reference/app-v2.md) |
| Provider SDK | `nuo-provider-sdk` | Provider WASM ABI (`::abi`), guest calling convention, and export macros (`no_std`-friendly) |
| File walking | `nuo-file-walk` | Directory traversal, ignore rules, and path pattern matching |
| OS primitives | `nuo-host` | Lightweight OS primitives for paths, processes, IPC, locks, and secure files, read-only instance discovery, and optional WebSocket dialing (`websocket` / `clipboard` / `image` / `fs-watcher` enabled on demand via features) |

For onboarding new frontends, see [Wire 54](docs/reference/wire-54.md). Client connections and scheduling are maintained by each application; see [ADR-0022](docs/adr/0022-wire-consumers.md) and [ADR-0023](docs/adr/0023-wire-routing.md).

### Compile-time support

`nuo-tool-macros` provides a standalone proc-macro crate for the Tool SDK. Tool execution decisions belong to the executing host, and project asset catalogs and admission belong to the server. The protocol only expresses state and requests shared across boundaries.

Host repositories: `../nuo-server-local` (headless daemon), `../nuo-cli-local` (terminal client), `../nuo-desktop-local` (desktop host). Each plugin lives in its own repository; see [plugin building and verification](https://github.com/runnuo/nuo-server/blob/main/docs/dev/internals/plugins.md).

When creating a new extension repository or choosing a package ID, see the [extension naming conventions](docs/reference/extension-naming.md).

To make custom tools usable by sub-agents, interactive workflows, and background schedules alike, start with [read-only delegation and ABI 4 receipts](docs/reference/delegated-tools.md). The [stock example](examples/stock/) includes a native tool, agent manifests, a WASM workflow, and offline contract cases.

Workflows can [durably await operator replies and reconcile write outcomes](docs/reference/durable-workflows.md).
The [draft review example](examples/human-review/) shows how to preserve the original task and cost accounting across restarts.
The [dispatch application example](examples/application-ui/README.md) shows how to let a local user fill in and confirm a set of fields in CLI or Desktop.
The [multi-turn conversation example](examples/conversation/README.md) uses a local streaming service to demonstrate session continuation, restart recovery, reply cancellation, and revoking provider permissions.
The [scheduled monitoring example](examples/monitoring/README.md) demonstrates installing read-only observer and reviewer agents, setting up a monitoring schedule, inspecting cross-cycle evidence, and revoking dispatch permissions.
The [deep research example](examples/research/README.md) demonstrates investigating conflicting sources in parallel, checking citations with read receipts, and re-investigating when the question changes.
The [multi-agent collaboration example](examples/collaboration/README.md) shows how to delegate a read-only lookup, share just the date with a reviewer, and revoke a queued assignment.
The [automated workflow example](examples/workflow/README.md) turns a structured stock receipt into a reviewed replenishment recommendation, on demand or on a schedule.
The [order approval example](examples/business/README.md) saves an order draft, asks the local owner to approve the exact submission and recovers lost replies from a simulated order system.
The [long-running workflow example](examples/autonomy/README.md) resumes two owner reviews across daemon restarts and preserves the original attempt, deadline and charges.
The [event-driven workflow example](examples/events/README.md) connects two installed guests, filters changes by key and keeps each subscriber's progress separate from the owner's inbox.
The [local search example](examples/local-search/README.md) combines a bilingual handbook, a glossary and a private manual. Completed citations remain available when another reader fails or times out.
The [dual-model review example](examples/multi-model/README.md) demonstrates how an owner authorizes models per step, caps spending, and verifies rate-limit fallback.
The [async media example](examples/media/README.md) demonstrates submitting image or video jobs, resuming polling after restart, canceling jobs, and revoking download permissions.
The [realtime voice example](examples/voice/README.md) uses synthetic audio to verify capture consent, bidirectional streaming, interruption, and re-authorization after disconnection.
The [controlled operation example](examples/computer-use/README.md) demonstrates sharing only designated form controls, approving changes one by one, or taking over mid-session to finish manually.

See [ADR-0041](docs/adr/0041-marketplace-package-ownership.md) for signed catalogs, dependency resolution and reviewed installation. The optional `nuo-host/marketplace` feature implements the common client path for Desktop and CLI.

The [third-party plugin isolation example](examples/marketplace/README.md) demonstrates installing, approving, and upgrading a static calculation tool on Linux x86_64 while verifying that file access, network access, and spawning child processes are all denied.

## Testing

Developers can reuse [`nuo-conformance` contract cases](crates/nuo-conformance/README.md)
and link verification results across shared contracts, host execution, and standalone plugins through the [scenario catalog](conformance/catalog.json).

```bash
cargo test --locked --workspace
cargo clippy --workspace --all-targets --locked -- -D warnings
```

Runtime assembly, SQLite, plugin hosting, and Provider test fixtures are managed by `../nuo-server-local`. The engine accesses host capabilities through ports. For real persistence tests, see `nuo-runtime` and `nuo-persistence` in Server.

[Project governance](docs/governance.md)
