---
id: ADR-0022
title: "Application-owned Wire consumers and host primitives"
status: accepted
date: 2026-12-20
scope: [nuo-protocol, nuo-host, nuo-wire-server, nuo-server, nuo-cli, nuo-desktop]
superseded_by: null
negative_knowledge: true
---

# 0022. Application-owned Wire consumers and host primitives

Third parties can connect to Wire 48 independently from JavaScript. The direct reason for removing the shared Rust client is that the lifecycles of the three callers have diverged: CLI needs multiple views and non-interactive execution, Desktop needs to update its UI in receive order, and plugin management only needs a single local request. Sharing one set of channels forces every client to deal with queues, defaults, and termination conditions it does not need.

## Decision and alternatives

| Concern | Ownership and trade-offs |
| --- | --- |
| Frames, rejection codes, handshake, subscription generations | [Protocol](../../crates/nuo-protocol/src/wire/rules.rs) maintains pure rules. Callers enable `wire` explicitly. The protocol requires no dialing, files, logging initialization, or task scheduling. |
| Addresses, identity, and endpoints | [Host](../../crates/nuo-host/src/discovery.rs) separates reading, validation, and explicit wake-up. The optional `websocket` feature shares address constraints, authenticated dialing, and network configuration. Token sources and connection timing are chosen by the application. |
| Publishing and cleanup | [Runtime](../../../nuo-server/crates/nuo-wire-server/src/serve_discovery.rs) holds the lease and verifies the PID and known process birth markers under a single-instance lock. When ownership cannot be verified, the record is preserved. |
| Management privileges | [Plugin commands](../../../nuo-server/src/commands/plugin.rs) connect only over local IPC. The server independently verifies the owner channel and forbids substituting loopback or authenticated WS. |
| Terminal | [CLI](../../../nuo-cli/src/transport/attach.rs) owns handshake waiting, request correlation, and multiplexed queues. Logging, monitor rows, diagnostics, and reconnection belong to CLI. Each `Hello` declares its interaction posture individually. |
| Desktop | [Desktop](../../../nuo-desktop/src/backend/wire.rs) uses a single task to serially handle the socket, control replies, and UI delivery. An independent `LocalOrchestrator` continues to support the offline engine and local storage. |

Keeping a unified SDK would save some I/O boilerplate, but would pull background tasks and CLI fan-out policies into the public API. Moving the entire SDK into the protocol or host crate would transfer the same coupling to even more consumers. We therefore delete the crate and keep the two clients' distinct event-handling strategies. Both clients still maintain their own I/O adapters, control waiters, and shutdown logic. Divergence is checked through shared pure rules, the same Wire server instance, and an independent JS consumer. No new runtime crate is added.

## Failure and capacity

> Queue-full semantics have been amended by [ADR-0027](0027-flow-control-is-backpressure.md): lossless paths wait (backpressure) when full rather than rejecting, dropping frames, or reporting link loss.

Each of CLI's four queue classes holds 256 frames, and the WebSocket adapter buffers roughly 32 frames in each direction. Desktop uses a 128-item command queue and a 1024-item UI event queue. Capacities are counted by items and do not guarantee a fixed memory ceiling. When full, new requests are rejected or session loss is explicitly reported to avoid silently skipping state changes. Desktop UI prompts reconnection via a dedicated overflow flag. Control replies are correlated by per-connection ID; disconnect fails waiters, and reconnect creates fresh state. Timeouts can happen after the server has already executed an operation, so automatic replay is forbidden.

## Compatibility and verification

This decision supersedes the shared-client requirement in ADR-0012, retains protocol ownership from ADR-0014 and lifecycle/privilege boundaries from ADR-0017, and updates the public library list in ADR-0020. Desktop's embedded mode uses the engine and providers directly, while external connections use only the public protocol and host capabilities.

Removing `nuo-client` is a Rust source-incompatible change. Existing references should migrate to `nuo_protocol::wire`, `nuo_host::discovery`, and `nuo_host::websocket`, with callers managing their own tasks and channels. This step preserved Wire 48; subsequent [ADR-0023](0023-wire-routing.md) has since retired that version. The current workspace was audited, while invisible external consumers could not be verified. Repositories should be updated in lockstep without modifying historical tags.

Original discovery lease and write tests remain in runtime. Original client handshake, unknown-frame, rejection-code, discovery, remote-address, WS heartbeat, and startup-progress tests move into CLI. The protocol layer verifies handshake versions and generations, and Desktop covers disconnects, stale subscriptions, and live cross-client connections. See the [Wire onboarding guide](../reference/wire-54.md).
