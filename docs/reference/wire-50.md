# Wire 50 Onboarding Guide

> This page documents a legacy protocol version. For current onboarding steps, see the [Wire 54 Onboarding Guide](wire-54.md).

The [protocol definition](../../crates/nuo-protocol/src/wire.rs) describes message structures and version requirements. The [server verification guide](../../../nuo-server-local/docs/reference/wire-protocol.md) provides a standalone WebSocket client example. CLI and Desktop each maintain their own interoperability tests.

## Upgrade boundary

Wire 50 and Wire 49 cannot be mixed. Stop the old daemon first, update Server, CLI, Desktop, and external clients together, and then start the server to republish the discovery record. Keep the session database; do not hand-edit legacy records or copy tokens.

Wire 50 changes only one fact representation: `MonitoredThread` no longer carries `elapsed_ms` (which changed on every read and could not be deduplicated), and instead carries `round_started_at_ms` (Unix milliseconds when the current round started), leaving elapsed time calculation to the reader's local clock; `updated_at` records when the row last underwent a semantic change. Streaming events are published only when facts change.

| Legacy usage | Wire 50 requirement |
| --- | --- |
| `MonitoredThread.elapsed_ms` | Replaced by `round_started_at_ms`; compute elapsed time with the local clock |
| `Hello.posture` omitted | Explicitly send `Interactive` or `Autonomous` |
| Omitting `Hello.posture` | Send `Interactive` or `Autonomous` matching actual interactive capability |
| `uds_path` and per-project discovery | Read `local_endpoint` from the global record and pass `project` to thread operations |
| Default thread, generation-0 responses | Specify `thread_id` explicitly and match responses by the positive `generation` returned in `Subscribed` |
| `Chat`, `CompleteInput`, `InputCompletions` | `Prompt`, `CompleteComposer`, `ComposerCompletions` (using `text` for completion input) |
| `Steer.input`, `FollowUp.input` | Unified under `message` |
| `InputRequest`, `InputReply` | `StdinRequest`, `StdinReply` |
| `QueryServerEndpoints`, `ServerEndpointsStatus` | Send `get_server_endpoints` via `Control` and parse `ControlReply.payload` |
| Shutting down, reloading, or switching listeners over Wire | Handled via local server management entry points; legacy commands are no longer accepted |

Rust consumers use `Discovery`, `ProviderPickerRow`, and `ProviderPickerSnapshot`. Legacy type aliases and the shared client crate have been removed. See [ADR-0023](../adr/0023-wire-routing.md) for rationale.

## Establishing a connection

- Locate the local discovery path with `nuo-server --print-discovery-path`. After reading [Discovery](../../crates/nuo-protocol/src/discovery.rs), verify the PID and available process birth markers, verify `protocol` equals `50`, and connect to local IPC via `local_endpoint`. Legacy records are unusable. Passive queries neither wake unpublished listeners nor clean up records.
- Each native IPC frame starts with a 4-byte big-endian unsigned length followed by that many bytes of UTF-8 JSON. Length excludes the prefix and is capped at 64 MiB. Close the connection on invalid lengths or truncated streams.
- Each WebSocket text message holds one JSON object; receivers can also decode binary JSON. Preserve proxy paths. Use WSS for remote hosts; plaintext is permitted only on loopback IPs. Authenticate with `Authorization: Bearer <token>` or subprotocol `bearer.<token>`. Never put tokens in URLs or logs. Long-lived connections should answer `Ping` frames and detect liveness loss.
- Plugin listings and mutations require owner local IPC. Authenticated loopback WebSocket connections still receive `owner_ipc_required`.

## Minimal round trip

Each snippet is a standalone client message. Replace placeholder thread IDs with values returned by the server. See [Wire](../../crates/nuo-protocol/src/wire.rs) for frame and field definitions and [version](../../crates/nuo-protocol/src/version.rs) for version rules.

1. Send `Hello` as the first frame. Each connection chooses `Interactive` or `Autonomous` independently and must declare it explicitly. Protocol version `50` must match exactly; product version is diagnostic only. The first reply must be `ServerHello` or `Error`; preserve the error code and close the connection on `protocol_mismatch`. For continuous monitoring, include `monitor` and read the `ServerHello.monitor` snapshot.

   ```json
   {"type":"Hello","protocol":50,"posture":"Interactive","monitor":{"watch":true,"include_idle":true}}
   ```

2. `ServerHello` does not guarantee the server is ready. During initialization, consume `Monitor.ServerPhaseChanged` until `Ready` or `Reloading`. `Failed` and `Draining` terminate onboarding. After creating a thread, wait for `ok` and `thread_id` in the matching `ControlReply`. `project` is an optional **absolute directory path on the server**: when supplied, the server checks that it exists and is a directory on the server; when omitted (or `null`), an unbound thread is created without guessing the daemon's own `cwd`.

   ```json
   {"type":"Control","request_id":1,"request":{"verb":"create_thread","project":"/path/on/server"}}
   ```

3. Send `Subscribe` on the same connection. `Subscribed` confirms only the subscription. Keep reading responses and submit input only after receiving `ThreadSnapshot` and `ThreadPhase.Ready` for that thread. `Pick` indicates explicit thread selection is required. `ThreadPhase.Failed` indicates startup failure.

   ```json
   {"type":"Subscribe","request_id":2,"target":{"kind":"attach","id":"THREAD_ID"}}
   ```

4. The example request uses composer completion, which requires no model inference. Match the response by `ComposerCompletions.request_id`. Even with a single thread, every `Request` and `Response` must specify `thread_id`.

   ```json
   {"type":"Request","thread_id":"THREAD_ID","request":{"CompleteComposer":{"request_id":7,"text":"/mod","cursor":4}}}
   ```

5. Unsubscribe before closing the connection. Unsubscribing does not delete the thread.

   ```json
   {"type":"Unsubscribe","thread_id":"THREAD_ID"}
   ```

## Concurrency and failure

- Read frames continuously from connection open. Replies, snapshots, and events may arrive back to back. `Control` and `Subscribe` share a per-connection request ID space. Do not reuse IDs while in flight; correlate `ControlReply`, `Subscribed`, `Pick`, and ID-bearing `Error` frames by `request_id` rather than arrival order. Request IDs inside thread requests are independent of outer control IDs.
- Each `Subscribed` on a connection assigns a strictly increasing positive integer [generation](../../crates/nuo-protocol/src/wire/rules.rs). Every `Response` must match the active subscription's `thread_id` and `generation` exactly. `ConversationCleared` and `ConversationReplaced` may transfer an old thread's generation to a new ID. Remove routes immediately on unsubscribe, `Exit`, or `ThreadPhase.Failed`, and rebuild state on reconnect.
- When a complete frame fails to decode, handshakes and one-shot requests report incompatibility; established event streams report the frame and continue reading the next frame. Transport errors, heartbeat timeouts, or EOF terminate the connection.
- Distinguish active close, server draining, and abnormal disconnect. Fail all pending requests, then resubscribe and receive fresh snapshots after reconnecting. After an operation times out, query its outcome before acting; never automatically replay side-effecting requests.
