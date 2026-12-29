# Responsibility split after removing `nuo-client`

2026-12-20 · Implemented; the following is a historical handoff record. For current ownership, compatibility, and test entry points, see [ADR-0022](../../adr/0022-wire-consumers.md), [ADR-0023](../../adr/0023-wire-routing.md), and [Wire 54](../../reference/wire-54.md). The old crate has been deleted; the legacy commands below are preserved only to explain the migration baseline.

## Migration goal

Use the protocol as the interoperability contract while each consumer owns its own connection, scheduling, and presentation. A new frontend should be able to connect, subscribe, send requests, and disconnect independently without depending on CLI channel layouts, global state, or UI code.

## Pre-migration evidence

Paths are relative to the pre-migration shared workspace root.

| Entry point | Legacy behavior and migration risk |
|---|---|
| Crate root and `transport` | The root module and `transport` used layered glob re-exports, mixing Wire types, logging, connections, and channels. Searching only for the crate name would miss indirect usage. |
| [Protocol definition](../../../crates/nuo-protocol/src/wire.rs) | Wire 48 already defined frames, handshake, version, and native codec. Cargo's `wire` feature was optional and previously enabled via the client crate. |
| Connection implementation | Allocated request IDs, correlated concurrent control responses, filtered stale generations per thread, distinguished server draining from abnormal disconnects, and terminated pending requests. Each behavior had to be preserved individually. |
| Remote targets | `POSTURE_OVERRIDE` was process-global state. Pass interaction posture as a per-connection `Hello` parameter so two connections in the same process do not interfere. |
| [Client discovery](../../../crates/nuo-host/src/discovery.rs) and server discovery | At handoff, the two files were byte-for-byte identical. Clients only need reading; publishing, leases, and conditional cleanup belong to the server. |
| CLI | Re-exported via `pub use nuo_client::transport`; callers heavily used `client::` and `transport::` aliases. Check interactive sessions, non-interactive execution, status monitoring, and diagnostics. |
| [Desktop](../../../../nuo-desktop-local/src/backend/mod.rs) | Directly destructured `ServerLink`, using `ClientTarget`, `ClientOutbound`, subscription events, and control replies. Keep local and remote connections without making Desktop depend on CLI. |
| Server admin commands | Operated on running instances via discovery and `control_with_reply`. After migration, continue using owner local IPC and forbid directly mutating a running instance's plugin state. |

## Evaluation gates

1. **Is the protocol self-sufficient?** List every rule that must match across implementations and where it is defined. Focus on handshake order, version rejection, request IDs, subscription generations, unknown frames, and shutdown. Interoperability rules that existed only in the Rust client implementation must be documented in the protocol spec and covered by executable tests first.
2. **What actually disappears after deletion?** Classify symbols and consumers into deleted, pushed down into shared crates, or moved back into applications. If CLI and Desktop end up duplicating the entire read/write loop and handshake state machine, revisit the boundary. Prefer extracting small pure state transitions or reusing existing transport primitives.
3. **New dependencies and maintenance cost.** Compare Cargo dependency graphs across workspaces before and after migration. Verify that the protocol layer introduces no networking, filesystem, logging subscriber, or task scheduling, and that the host layer does not start understanding thread subscriptions, control requests, or UI. Verify feature independence with real builds.
4. **External compatibility.** Audit release tags, manifests, CI, examples, downstream repositories, and visible consumers. Deleting the crate breaks Rust source depending on it; wire compatibility must be verified separately. State unknown external surface areas in the handoff and preserve existing releases and historical tags.
5. **Failure semantics.** Verify slow consumers, connection cancellation, out-of-order control responses, server draining, disconnects, and reconnections item by item. Queue capacities, timeouts, and reconnection policies are chosen explicitly by each application. Never silently drop terminal events or automatically replay side-effecting requests.

## Target ownership

| Existing component | Target location and boundary |
|---|---|
| Wire, version, discovery record format, error codes, native frame codec | Reuse `nuo-protocol`. Pure rules that must agree across implementations live in the protocol layer and can be unit-tested without starting network or OS services. |
| Discovery file path, secure read, process identity, platform IPC | Prefer reusing `nuo-host` modules (`paths`, `ipc`, `process`, `secure_file`). Add only missing general-purpose primitives. |
| `write_global`, `DiscoveryLease`, process-identity-based cleanup | Keep in `nuo-runtime` on the server. Clients reading stale or corrupted records never delete files. |
| `attach`, `control`, `monitor`, `remote`, `ready`, `lifecycle` | Split and assign by caller. Applications own connections, tasks, queues, subscriptions, cancellation, and reconnection. Reuse existing netune, native IPC, and codecs for transport. Extract shared logic only when two callers genuinely need identical rules. |
| `ServerLink`, `ClientOutbound`, `LinkEvent`, `LinkLostMarker` | Evaluate each individually. They describe an in-process implementation and must not become protocol messages or required third-party interfaces. |
| Status output, startup progress copy, diagnostic hints, log initialization | Own in each application entry point. Audit callers first and delete unused helpers. Log directories, subscribers, and process roles are chosen by the host application. |
| `rows.rs` updates and sorting | Keep in CLI's monitor state module while CLI-only. Move to `nuo-view` only when cross-view reuse actually exists. |

## Historical implementation plan

### 1. Pin the baseline

Run from the shared workspace root. The commands below served as the handoff verification checklist and were not run during the initial documentation delivery.

```sh
rg -n --hidden -g '!target' -g '!.git' 'nuo-client|nuo_client|ClientOutbound|ServerLink|ClientTarget|pub use .*transport' nuo-lib nuo-server nuo-cli nuo-desktop
for repo in nuo-lib nuo-server nuo-cli nuo-desktop; do
  (cd "$repo" && cargo metadata --locked --format-version 1 --no-deps > "/tmp/$repo-before.json")
done
(cd nuo-lib && cargo test --locked -p nuo-client)
python3 nuo-lib/scripts/check_architecture.py
```

Inventory the original tests and record a migration destination for each. Preserve assertions covering unknown frames, rejection codes, discovery records, WebSocket round trips, and liveness. Establish a behavioral baseline before editing code and note any pre-existing failures.

### 2. Separate protocol rules and discovery ownership

Reuse the existing `nuo_protocol::wire`. Add minimal round-trip examples for shared handshake and frame-handling rules. Migrate discovery read/write ownership to eliminate duplicate files. Clean up logging and view helpers in parallel. Keep this step independently compilable.

### 3. Migrate consumer by consumer

Start with Server management commands that only need local control requests, then migrate the long-lived connections in CLI and Desktop. When migrating the second long-lived consumer, review the first split to avoid duplicating the entire state machine. After finishing each consumer, remove its old dependency and build it standalone. Consumers needing the codec declare `nuo-protocol`'s `wire` feature directly instead of relying on another crate enabling it transitively.

### 4. Remove the crate and clean up constraints

- Remove `nuo-client` from `nuo-lib/Cargo.toml`'s `default-members` and workspace members, and check `Cargo.toml`, `Cargo.lock`, and build scripts across workspaces. Update affected lockfiles via Cargo without upgrading unrelated dependencies.
- Remove legacy glob re-exports and compatibility aliases in CLI. Delete the crate once zero consumers remain.
- Independently check dependency boundaries in each workspace to prevent reverse dependencies.
- Update READMEs, examples, release manifests, and current architecture docs. Add a decision record documenting the impact on ADR-0012, 0014, 0017, and 0020 while preserving historical context. Legacy source links in this document are pre-migration pointers; fill in replacement locations on wrap-up.

## Acceptance matrix

| Scenario | Pass criteria |
|---|---|
| Standalone protocol implementation | A minimal test client completes `Hello`, subscribe, request, event receipt, and disconnect using only the protocol and basic transport, without importing any application's internal modules. |
| Local discovery | Missing, corrupted, and stale records are diagnosable. Passive queries never activate services or delete another process's record. An old process exiting never removes a newer instance's record. |
| Local and remote | Both CLI and Desktop work over local IPC and remote WebSocket. Custom paths, authentication, version rejection codes, unknown-frame tolerance, and shutdown behavior are preserved. Tokens never appear in logs. |
| Concurrency and isolation | Out-of-order concurrent control responses still match the right waiter. Late events from an old subscription generation do not pollute a new session. Separate connections can use different interaction postures. |
| Failure and resource reclamation | All waiters reach a terminal state after disconnect and background tasks exit cleanly. Active close, server draining, and network failure are distinguished. No duplicate submission or unbounded retries. |
| Privileges | Plugin management retains its owner local IPC restriction; neither remote connections nor loopback WebSocket receive equivalent privileges. |
| Migration completeness | All four workspaces build independently, the dependency graph contains no legacy crate, and code and active build constraints contain no legacy entry points. Historical ADRs, changelogs, and this handoff doc may retain the old name. |

Recommended wrap-up commands are listed below. Add cross-process tests per platform and explain any tests that cannot run.

```sh
(cd nuo-lib && cargo test --locked -p nuo-protocol --features wire && cargo test --locked -p nuo-host)
(cd nuo-server && cargo test --locked -p nuo-runtime --lib && cargo test --locked -p nuo-server)
(cd nuo-cli && cargo test --locked -p nuo-cli -p nuo-view --lib)
(cd nuo-desktop && cargo test --locked)
for repo in nuo-lib nuo-server nuo-cli nuo-desktop; do
  (cd "$repo" && cargo check --locked --workspace --all-targets)
done
python3 nuo-lib/scripts/check_architecture.py
rg -n --hidden -g '!target' -g '!.git' -g '!*.md' 'nuo-client|nuo_client' nuo-lib nuo-server nuo-cli nuo-desktop
```

The final search exits with status 1 when there are no matches. Inspect active Markdown files and lockfiles separately. Do not delete tests, weaken permissions, or widen dependency allowlists just to make checks pass.
