---
id: ADR-0027
title: "A slow consumer is backpressure, never a link failure"
status: accepted
date: 2026-12-21
scope: [nuo-protocol, nuo-server, nuo-sessions, nuo-cli, nuo-desktop]
supersedes: [ADR-0022 (capacity section only)]
negative_knowledge: true
---

# 0027. A slow consumer is backpressure, never a link failure

## Context

A client that could not keep up used to be reported as a lost server. The
mechanism was the same in both frontends:

- the CLI's wire reader (`nuo-cli/src/transport/attach.rs`) delivered frames
  with `try_send` into 256-slot queues and, on `Full`, ended the link with
  `"Wire consumer stalled: event queue full"`. The notice told the operator
  `Lost the connection to the session server: … reconnect with \`nuo\``.
- the desktop bridge (`nuo-desktop/src/backend/bridge.rs`) dropped the event,
  raised an overflow flag, tore the connection down and told the operator to
  `Reconnect to refresh the session`.

The user-visible consequence: a session streaming output fast enough to
outrun its own UI disconnected, re-dialed, replayed a full `ThreadSnapshot`
into the same slow consumer, and disconnected again — a self-sustaining loop
of "lost connection" notices, none of which named the real cause.

The amplifier sat on the server. `MonitorTracker::row()`
(`nuo-server/crates/nuo-sessions/src/monitor.rs`) stamped `now()` into
`updated_at` and recomputed `elapsed_ms` on every projection, so the relay in
`nuo-server/src/hosting/registry/resolution.rs` published a `ThreadUpdated`
frame for **every** observed response — one monitor frame per streamed token,
un-coalesced (the 8 ms coalescing window applies only to content deltas), and
different every time so no consumer could deduplicate it.

## Decision

**A data path is lossless and backpressured. It never drops a frame and never
declares a fault because the consumer is behind.** Flow control travels
backwards: a blocked writer stops reading the socket, the socket fills, the
server's writer stops. That is the whole story; nothing needs to be invented
to make it work.

The invariants, each testable:

| ID | Invariant |
| --- | --- |
| `[INV-FLOW-01]` | A lossless path never `try_send`s. Full means "wait", never "drop" and never "fail". |
| `[INV-FLOW-02]` | Consumer speed is not a fault. Only the socket may announce a lost link: an I/O error, a peer close, a protocol violation. |
| `[INV-FLOW-03]` | Derived values do not go on the wire, and a derived row must not read the clock: a projection that changes by itself can never be deduplicated. Publish only what changed. |
| `[INV-FLOW-04]` | One path per fact. A subscribed session's transcript comes from the response stream; the monitor row is the summary of *other* threads, not a second copy of the same detail. |
| `[INV-FLOW-05]` | Snapshots are idempotent, so reconnect is just re-subscription. No sequence numbers, acks, or replay protocols. |

A notice branches on the **typed** cause (`LinkLoss::Transport` vs
`LinkLoss::ServerShutdown`), not on a string: a transport drop leaves the
session hosted, an orderly server shutdown does not, and one sentence cannot
honestly cover both.

## What this ADR changes

1. `nuo-cli` wire reader: `deliver!` awaits capacity instead of `try_send`.
   The `try_send` failure branch is deleted, so `"Wire consumer stalled: event
   queue full"` can no longer be produced by any execution path.
2. `nuo-cli` handshake buffering no longer treats a monitor burst during
   subscribe/initialization as a queue overflow; the handshake is the reader.
3. `nuo-cli` outbound: a full outbox is **backpressure** (`LinkSendBusy`,
   Warning: "that action was not sent"), not a lost connection
   (`LinkSendFailed`, Error). Control verbs wait for capacity under one
   deadline instead of failing instantly.
4. `nuo-cli` notices: `LinkLost` carries `LinkLoss`; the text no longer
   instructs `reconnect with \`nuo\`` — the client reconnects on its own, and
   the instruction was a dead end (and, after a re-subscription replay, a
   trigger for the next notice).
5. `nuo-sessions` `MonitorTracker`: `row()` reads no clock; `updated_at` is
   stamped in `observe()` only when the row's meaning changed, so it is a
   change-event stamp (a fact, like `mtime`), not a per-projection `now()`.
6. `nuo-server` relay: `ThreadUpdated` is published only when the row differs
   from the last one published. A streamed delta inside a running round folds
   to the same row and publishes nothing.
7. `nuo-cli` applier: applying an identical row set returns `false` — no
   repaint without a change.
8. **Wire 50**: `MonitoredThread` drops `elapsed_ms` and gains
   `round_started_at_ms: Option<u64>` — the cause, from which each reader
   derives elapsed against its own clock. Protocol constant, the independent JS
   consumer, the Wire guide (renamed `wire-50.md`), reference docs and the
   release-manifest fixtures move together.
9. **Desktop parity**: `UiSender::send` is `async` and awaits capacity; the
   `overflow` flag, the dropped event and the
   `"Desktop event queue full. Reconnect to refresh the session."` message are
   deleted, and the pump's `stalled()` teardown of the link is gone. The
   synchronous emitters (`LocalOrchestrator::start`, `refresh_threads`,
   `refresh_provider_picker`, `toggle_favorite`, `rename_thread` and the
   `BackendManager` methods that call them) became `async`.
10. **CLI single-loop translation.** The event loop is the one owner of the
    connection's inbound streams and of translation state. The three
    spawned translator tasks, the 1024-slot mutation queue that fed them and
    the translator-side stream-coalescing timer are deleted:
    - `translators/response` and `translators/monitor` are **synchronous**
      state machines. Each consumes frames and appends `AppMutation`s to an
      outbox; the loop drains the outbox and applies it in the same pass.
      `CopyToClipboard` runs on its own task with the clipboard timeout
      instead of awaiting inside translation.
    - `event_loop::link::LinkTranslation` holds the per-connection translation
      state (`TranslatorState`, the monitor row cache, the three receivers
      and the reader's `link_lost` marker). The supervisor no longer spawns
      translators: on every (re)connect it queues `LinkEstablished` and then
      `LoopInput::LinkHandoff(LinkInputs)` on the ordered inbox, and the loop
      installs the streams. Because the loop drains its inbox completely
      before it polls the streams, "`req_tx` is installed before the first
      frame is read" (`[INV-SRVPHASE-09]`) is structural rather than an
      ordering convention between tasks. A handoff first sweeps the old
      connection (buffered frames translated and applied, recorded transport
      failure disclosed) and resets every per-connection fact, so reconnect
      ordering is deterministic even with the zero-backoff first local retry.
    - The inbox (`LoopInput`) carries only what genuinely originates outside
      the loop: supervisor link lifecycle and control-verb / blocking-task
      receipts (link-open failure, usage/endpoint replies).
    - `UiRuntime` shrinks to the out-of-loop coordination trio: the inbox sink
      and the `dirty`/`dirty_notify` wakeup pair. The `is_responding`,
      `awaiting_oauth_add` and `viewed_session_id` mirrors are deleted; the
      in-loop translator reads those facts from `App` at translation time, so
      they are never frame-stale.
    - Stream coalescing is the loop's existing `STREAM_FRAME_INTERVAL` frame
      gate: a coalescible delta inside the paint budget is translated and
      applied without ending the wait; the sleep arm wakes at the budget
      boundary. The frozen (terminal-too-small) pass polls the handed-off
      streams too, so server state stays current while frozen.

## Explicitly rejected

- **Growing the queues.** A bigger number moves the cliff; it does not remove
  it. Backpressure has no cliff.
- **Silently dropping the last update.** A lossless stream cannot drop; a lossy
  one (cursor, hover) has no reason to be on the same path.
- **Reporting a slow consumer as a reconnect.** It is false (the connection is
  healthy) and it feeds the replay loop that produced the original symptom.
- **A resumable protocol.** Snapshots are already idempotent
  (`[INV-FLOW-05]`); a watermark would be machinery with no fact behind it.

## Deferred, with their scope named

- **The translator's per-thread harness mirror is protocol-fold state, not a
  duplicate of `App`.** Now that translation runs in the loop, a later pass
  may ask whether `ThreadTranslatorState`'s `provider`/`model`/`effort`/
  `harness` fields can be read from `App` rather than mirrored. It is
  deliberately *not* assumed: `thread_generations`, `needs_round_rebase`,
  `retry_progress` and `reasoning_start` are protocol-fold facts `App` never
  holds, and the translator's mirror is reset per connection while `App`
  survives reconnects. That merge is a separate decision with its own parity
  argument.
- **Desktop outbound command queue.** `BackendManager`'s `Command` sends into a
  128-slot queue still `try_send` and return `"Wire queue: …"` on `Full`. That
  is an honest error to the caller (not a false disconnect), but by
  `[INV-FLOW-01]` it should await capacity; the sync request methods must
  become `async` first.
- **The local desktop agent's response channel** is `mpsc::unbounded_channel`
  feeding a pump task. Backpressure reaches the agent only through the pump
  stalling; making the agent's sender bounded is a separate change inside
  `nuo-agent`.

## Verification

- `nuo-cli`: `transport::tests::a_slow_consumer_backpressures_the_link_instead_of_killing_it`
  — an unconsumed queue holds the reader, does not end the link, and yields
  every frame in order once drained.
- `nuo-sessions`: `monitor::tests::a_running_round_republishes_nothing_for_its_deltas`
  — ten streamed deltas leave the row byte-identical.
- `nuo-cli`: `shell::tests::link_resilience::*` and
  `shell::app::notice_catalog::tests::*` pin the disclosure contract and the
  severities of the two link notices.
- `nuo-desktop`: `backend::bridge::tests::a_full_queue_parks_the_producer_instead_of_dropping_or_failing`
  — a full UI queue holds the producer, never resolves the send as lost, and
  drains every event in order.
- `nuo-protocol`: the round-trip and older-producer tests carry
  `round_started_at_ms`; no payload field is derived from the clock.
- `nuo-cli`: `shell::event_loop::translators::response::tests::*` — the
  synchronous translator's emitted mutation sequence is pinned before the
  applier runs (stream ordering, generation retirement, OAuth add-flow
  suppression, viewed-session scoping, seeded attribution, exit).
- `nuo-cli`: `shell::event_loop::link::tests::*` — a handoff sweeps the old
  stream's buffered frame, discloses its recorded transport failure exactly
  once, treats a clean close as silent, resets per-connection translation
  state, and classifies stream deltas as coalescible only while a thread is
  live.
- `nuo-cli`: `shell::event_loop::link_handoff_tests::a_handoff_installs_before_the_first_frame_is_readable`
  — the inbox drains `LinkEstablished` and the handoff completely before any
  pre-buffered frame can be consumed (`[INV-SRVPHASE-09]`).
