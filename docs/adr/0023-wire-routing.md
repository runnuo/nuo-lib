---
id: ADR-0023
title: "Explicit Wire routing and subscription ownership"
status: accepted
date: 2026-12-20
scope: [nuo-protocol, nuo-agent, nuo-server, nuo-cli, nuo-desktop]
superseded_by: null
negative_knowledge: true
---

# 0023. Wire 49 and subscription ownership

[ADR-0022](0022-wire-consumers.md) established that each application manages its own connections independently. This decision retires its interim Wire 48 compatibility clause. Clients and server ship together and reject version downgrades, legacy discovery records, and address-less requests. Older clients must upgrade. Session storage formats are unaffected by this decision.

## Trade-offs

| Issue | Decision and rationale |
| --- | --- |
| Version admission | Accept only protocol number 49. Product version is diagnostic only. Guessing protocol capability from product version falsely rejects different builds speaking the same protocol. |
| Discovery and working directory | Host discovers the machine-wide instance, and runtime publishes the record. Project paths participate only in thread selection and creation. Reading legacy address aliases can cause different programs to select different endpoints. |
| Routing | Every request and response carries a thread ID. The server assigns monotonically increasing subscription generations per connection. Events bind their source before entering the shared queue; stamping the current subscription's generation at dequeue time would misdeliver queued events to a newer subscription. |
| Thread renaming | Only switching events verified against the old route may transfer a generation, removing the replaced route. No permanent alias table is needed. Resubscribing allocates a fresh generation. |
| Termination and congestion | Termination requests check instance identity against the event channel. All observers receive `Exit` from the same dispatcher, and terminal states clear routes immediately. Forwarding tasks and interactive leases are owned by the subscription so both cancellation and failure run cleanup paths. |
| Interactive availability | The protocol only defines declarations. Security policies evaluate the count of active interactive leases; automated connections do not affect the count. Tracking only a raw counter cannot identify which client departed. |
| Thread construction | Register the receiver and read the phase inside the same critical section. Hold the corresponding write lock when publishing the initial snapshot and `Ready`. Cancellation and promotion are mutually exclusive; a stale task must never remove a successor's registration or mailbox. |
| Endpoint queries | Each listener instance holds read-only state. Queries use connection-level `GetServerEndpoints`; only owner IPC sees local addresses, and no endpoint report carries credentials. Process-global TCP management objects and obsolete control commands are removed. |
| Desktop operations | Single-view switches serialize on subscription confirmation. Deletion uses `PurgeThreads` with explicit target IDs and checks skip reasons in the result. Stopping a driver does not delete history. |
| Crate boundaries | Keep the split between pure protocol rules, host I/O, runtime subscriptions, and application event loops. Place forwarders and routing tables in the same runtime module to avoid exposing their coordination internals. Internal state without an independent consumer is not split into its own crate. |

Each subscription adds one forwarding task, and routing table size scales linearly with active subscriptions. After disconnect, clients re-handshake and resubscribe without resuming prior generations. Retrying side-effecting operations still requires checking outcomes first.

[Onboarding and verification](../reference/wire-54.md) includes standalone client and isolated daemon tests. Dependency boundaries in this repository are verified by the [local architecture check](../../scripts/check_architecture.py).
