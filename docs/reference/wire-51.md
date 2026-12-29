# Wire 51 Onboarding Guide

> This page documents a legacy protocol version. For current onboarding steps and controlled form messages, see the [Wire 54 Onboarding Guide](wire-54.md).

The [protocol definition](../../crates/nuo-protocol/src/wire.rs) describes frame formats and message structures. The [server onboarding guide](../../../nuo-server-local/docs/reference/wire-protocol.md) explains how to verify general operations with a standalone WebSocket client. Voice sessions use dedicated local owner IPC connections.

## Upgrading from Wire 50

Wire 51 adds `Voice` requests and `VoiceEvent` events. Legacy [Wire 50](wire-50.md) handshakes receive `protocol_mismatch`. Stop the old daemon first, update Server, CLI, Desktop, and external clients together, and then start the server to republish the discovery record. Keep the session database; do not hand-edit discovery records or copy tokens.

Rust clients matching exhaustively on `Wire` must handle the two new variants. Providers may declare an optional `[voice]` section in their manifests. When constructing `ProviderPluginManifest` explicitly, set `voice: None` or specify the voice model and formats. Neither plugin declarations nor capture consent substitute for owner authorization of the service endpoint.

## Establishing a connection

- Locate the local [discovery record](../../crates/nuo-protocol/src/discovery.rs) with `nuo-server --print-discovery-path`. Verify the PID, available process birth markers, and that `protocol` is `51`. Connect to native IPC via `local_endpoint` and safeguard the discovery record.
- Each native IPC frame consists of a 4-byte big-endian unsigned length followed by that many bytes of UTF-8 JSON. Length excludes the prefix and is capped at 64 MiB. Close the connection on invalid lengths or truncated frames.
- Each WebSocket text message carries one JSON object. Use WSS for remote hosts; plaintext is permitted only on loopback IPs. Authenticate with `Authorization: Bearer <token>` or subprotocol `bearer.<token>`, and never put tokens in URLs or logs. Long-lived connections should answer `Ping` frames and detect liveness loss. Even when authenticated over loopback, plugin management and voice operations require local owner IPC.
- Send `Hello` as the first frame. Choose `Interactive` or `Autonomous` according to interactive capability. Both sides must share the exact [protocol version](../../crates/nuo-protocol/src/version.rs); product version is diagnostic only. The example below is for a connection that does not subscribe to monitoring.

```json
{"type":"Hello","protocol":51,"posture":"Interactive"}
```

The first reply must be `ServerHello` or `Error`. On error, preserve the error code and close the connection. If the server is still initializing, keep reading `Monitor.ServerPhaseChanged` until `Ready` or `Reloading` before issuing application requests. Close the connection on `Failed` or `Draining`.

## Bidirectional voice

Open a fresh local owner IPC connection for each voice session and omit `monitor` in `Hello`. Obtain explicit user consent for capture first. Once the server is ready, send `Voice` with action `open` as the first request; the entire connection is dedicated to this single voice session. The client declares an installed provider ID and the formats it supports. The format list must contain at least one entry with no duplicates. Model and service endpoint are resolved by the server.

```json
{"type":"Voice","request":{"action":"open","provider":"studio-voice","consent":true,"formats":["pcm16_16000","pcm16_24000"]}}
```

Both the request's `request` field and the reply's `event` field must be JSON objects with explicit field names. Positional arrays, duplicate fields, and unknown fields are rejected. After receiving `ready`, confirm the selected format was in the proposed list before starting capture and playback devices. The example reply selects 16 kHz.

```json
{"type":"VoiceEvent","event":{"event":"ready","format":"pcm16_16000"}}
```

Both ends use the same mono, little-endian, signed 16-bit PCM format. Each `audio` message carries a single 20 ms frame of raw samples, with `pcm` encoded in standard Base64 including required padding characters. No file headers are transmitted.

| Format | Samples per frame | Decoded bytes |
| --- | ---: | ---: |
| `pcm16_16000` | 320 | 640 |
| `pcm16_24000` | 480 | 960 |

Input and output each maintain a contiguous `seq` starting from `0`, with at most one frame awaiting acknowledgment per direction. After sending, continue processing messages in the other direction and local abort signals so neither side stalls waiting on the other.

| Direction | Audio | Acknowledgment |
| --- | --- | --- |
| Capture | Client sends `Voice.request` with `action="audio"`, `seq`, `pcm` | Wait for `VoiceEvent.event` with `event="ack"` and matching `seq` before sending the next frame |
| Playback | Client receives `VoiceEvent.event` with `event="audio"`, `seq`, `pcm` | Validate sequence number and frame length; after playback completes, send `Voice.request` with `action="played"` and the same `seq` |

For example, after finishing playback of the first frame, the client sends:

```json
{"type":"Voice","request":{"action":"played","seq":0}}
```

- For a normal shutdown, stop capture, wait for the final input frame's `ack`, and then send `finish`. Keep playing and acknowledging output frames until `ended` arrives.
- On user interruption, immediately stop capture and playback, discard unplayed buffered audio, and send `interrupt`. To cancel the entire session, send `cancel`. Both end the voice session on the current connection with terminal events `interrupted` and `cancelled`, respectively. Release devices without waiting for server confirmation.
- On error, revoked authorization, timeout, or disconnect, release capture and playback resources and discard all in-flight frames. The next session requires fresh consent and format negotiation. Never automatically replay audio.

See the [voice contract](../../crates/nuo-protocol/src/voice.rs) for message definitions and validators. Use the [loopback example](../../examples/voice/README.md) to test capture and playback flows. For messages between server and upstream, see the [streaming voice provider interface](../../../nuo-server-local/docs/how-to/provider-plugins.md#streaming-voice).

## Threads and monitoring

Regular threads and monitoring share one connection. To monitor, add `"monitor":{"watch":true,"include_idle":true}` to `Hello` and read the `ServerHello.monitor` snapshot. Compute current round elapsed time from the local clock and `MonitoredThread.round_started_at_ms`. `updated_at` records when the row last underwent a semantic change.

1. Create a thread once the server is ready. If specifying `project`, pass an absolute directory path that exists on the server; omit it or pass `null` to create an unbound thread. Check `ok` and `thread_id` in the matching `ControlReply` and substitute the returned value for `THREAD_ID` below.

   ```json
   {"type":"Control","request_id":1,"request":{"verb":"create_thread","project":"/path/on/server"}}
   ```

2. Send `Subscribe` on the same connection. `Subscribed` confirms only the subscription. Keep reading responses and submit input only after receiving `ThreadSnapshot` and `ThreadPhase.Ready` for that thread. `Pick` indicates explicit thread selection is required. `ThreadPhase.Failed` indicates startup failure.

   ```json
   {"type":"Subscribe","request_id":2,"target":{"kind":"attach","id":"THREAD_ID"}}
   ```

3. The example request uses composer completion, which requires no model inference. Match the response by `ComposerCompletions.request_id`. Even with a single thread, every `Request` and `Response` must specify `thread_id`.

   ```json
   {"type":"Request","thread_id":"THREAD_ID","request":{"CompleteComposer":{"request_id":7,"text":"/mod","cursor":4}}}
   ```

4. Unsubscribe before closing the connection. Unsubscribing does not delete the thread.

   ```json
   {"type":"Unsubscribe","thread_id":"THREAD_ID"}
   ```

## Thread concurrency and failure

- Read frames continuously. Replies, snapshots, and events may arrive back to back. `Control` and `Subscribe` share a per-connection request ID space. Do not reuse IDs while in flight; correlate `ControlReply`, `Subscribed`, `Pick`, and ID-bearing `Error` frames by `request_id`. Request IDs inside thread requests are independent of outer control IDs.
- Each `Subscribed` on a connection assigns a strictly increasing positive integer [generation](../../crates/nuo-protocol/src/wire/rules.rs). Every `Response` must match the active subscription's `thread_id` and `generation` exactly. `ConversationCleared` and `ConversationReplaced` may transfer an old thread's generation to a new ID. Remove routes immediately on unsubscribe, `Exit`, or `ThreadPhase.Failed`.
- When a complete frame fails to decode, handshakes and one-shot requests report incompatibility; established thread event streams report the frame and continue reading the next frame. Transport errors, heartbeat timeouts, or EOF terminate the connection.
- Distinguish active close, server draining, and abnormal disconnect. Fail all pending requests, then resubscribe and receive fresh snapshots after reconnecting. After an operation times out, query its outcome before acting; never automatically replay side-effecting requests. See [ADR-0023](../adr/0023-wire-routing.md) for onboarding ownership.
