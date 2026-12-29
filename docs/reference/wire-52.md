# Wire 52 Onboarding Guide

> This page describes a previous version. See the [Wire 54 guide](wire-54.md) for current clients.

The [protocol definition](../../crates/nuo-protocol/src/wire.rs) describes frame formats and message structures. The [server onboarding guide](../../../nuo-server-local/docs/reference/wire-protocol.md) provides a standalone WebSocket verification procedure. Controlled forms and voice each use dedicated local owner IPC connections.

## Upgrading from Wire 51

Wire 52 adds `Computer` requests and `ComputerEvent` events. [Wire 51](wire-51.md) handshakes receive `protocol_mismatch`. Stop the old daemon first, update Server, CLI, Desktop, and external clients together, and then start the server to republish the discovery record. Keep the session database; do not hand-edit discovery records or copy tokens.

Rust clients matching exhaustively on `Wire` must handle the two new variants. Provider manifests may omit `[computer]`. When constructing `ProviderPluginManifest` explicitly, set `computer: None` or specify one exact operation model ID. Installing a plugin does not automatically grant observe or operate permissions.

## Establishing a connection

- Locate the local [discovery record](../../crates/nuo-protocol/src/discovery.rs) with `nuo-server --print-discovery-path`. Verify the PID, available process birth markers, and that `protocol` is `52`. Connect to native IPC via `local_endpoint` and safeguard the discovery record.
- Each native IPC frame consists of a 4-byte big-endian unsigned length followed by that many bytes of UTF-8 JSON. Length excludes the prefix and is capped at 64 MiB. Close the connection on invalid lengths or truncated frames.
- Each WebSocket text message carries one JSON object. Use WSS for remote hosts; plaintext is permitted only on loopback IPs. Authenticate with `Authorization: Bearer <token>` or subprotocol `bearer.<token>`, and never put tokens in URLs or logs. Long-lived connections should answer `Ping` frames and detect liveness loss. Even when authenticated over loopback, plugin management, controlled forms, and voice operations require local owner IPC.
- Send `Hello` as the first frame. Choose `Interactive` or `Autonomous` according to interactive capability. Both sides must share the exact [protocol version](../../crates/nuo-protocol/src/version.rs); product version is diagnostic only. The example below is for a connection that does not subscribe to monitoring.

```json
{"type":"Hello","protocol":52,"posture":"Interactive"}
```

The first reply must be `ServerHello` or `Error`. On error, preserve the error code and close the connection. If the server is still initializing, keep reading `Monitor.ServerPhaseChanged` until `Ready` or `Reloading` before issuing application requests. Close the connection on `Failed` or `Draining`.

## Controlled forms

A session operates on an isolated terminal form. Coordinates refer only to cells inside that form. The protocol has no operations to access other windows, the system keyboard, mouse, clipboard, or files.

### Opening a session and scoping access

After obtaining explicit user consent to share, open a fresh local owner IPC connection with `Hello` omitting `monitor`. Once the server is ready, send `open` as the first `Computer.request.action`. The server checks the installed provider plugin and the separate `computer.toml` authorization. Clients cannot specify models, target URLs, or OS paths.

The example below shares `note` and `ready` with the provider and allows it to propose toggling `ready` only. The third control, `private`, keeps its ID, label, and value strictly local. Because the form ID and information for observed controls are sent to the provider, choose identifiers and content accordingly.

```json
{
  "type": "Computer",
  "request": {
    "action": "open",
    "provider": "studio-computer",
    "consent": true,
    "surface": {
      "id": "dispatch",
      "controls": [
        {
          "id": "note",
          "row": 1,
          "label": "Packing note",
          "state": {
            "kind": "text",
            "value": ""
          }
        },
        {
          "id": "ready",
          "row": 3,
          "label": "Ready for review",
          "state": {
            "kind": "checkbox",
            "value": false
          }
        },
        {
          "id": "private",
          "row": 5,
          "label": "Local memo",
          "state": {
            "kind": "text",
            "value": "Owner only"
          }
        }
      ]
    },
    "observe": [
      "note",
      "ready"
    ],
    "operate": [
      "ready"
    ]
  }
}
```

- The form is 72 columns by 16 rows with 1 to 16 controls. Row indices start at 0, and at most one control may occupy a row. Hiding other controls preserves original row numbers.
- Provider, form, and control IDs are up to 64 characters using lowercase ASCII letters, digits, and single internal hyphens. Control IDs are unique within a form.
- Labels are 1 to 24 printable ASCII characters and cannot be all spaces. Text box values may be empty and hold up to 40 printable ASCII characters. Checkboxes use booleans.
- `observe` must list at least one existing control. `operate` may list only controls present in `observe`; an empty array means read-only. Duplicates are forbidden in both lists. In CLI, specify session permissions with `--consent`, `--observe`, and `--operate`.

### Step-by-step approval

On receiving `review`, verify the current form, control ID, proposed operation, and expiry, and display them to the user. A checkbox `click` must match the control ID, its row `y`, and the three-cell hit area `x=0..2`. Text boxes replace their full content with `set_text`, such as `{"kind":"set_text","target":"note","text":"Fragile"}`. In the example above, `note` is observe-only, so the provider cannot request that edit.

```json
{"type":"ComputerEvent","event":{"event":"review","ticket":"82f99b4f-e676-4563-804b-aa255c664321","operation":{"kind":"click","target":"ready","x":1,"y":3},"ttl_ms":30000}}
```

When the user agrees, send back only the ticket for that proposal; never attach substitute actions or arguments. A ticket is a lowercase hyphenated UUIDv4, valid for a single approval on the current connection, expiring at most 30 seconds after the server emits it. Expiry closes the connection; tickets cannot be transferred or replayed.

```json
{"type":"Computer","request":{"action":"approve","ticket":"82f99b4f-e676-4563-804b-aa255c664321"}}
```

On success, the server returns a `ComputerEvent` with `event.event = "applied"` and `event.surface` containing the complete local state. Refresh the local UI from this state while preserving the original sharing boundaries. Every new proposal requires separate approval. Stop immediately on out-of-bounds actions, revoked grants, or connection errors; never continue automatically.

### Takeover and shutdown

While waiting for a provider proposal or for user confirmation, the client may send `takeover` at any time. The server disconnects upstream, invalidates any pending ticket, and returns the current complete form via `taken_over`. Automated control cannot be resumed on the same connection.

```json
{"type":"Computer","request":{"action":"takeover"}}
```

After receiving `taken_over`, the user can use `manual` to operate any control on the form, including controls never shared with the provider. Manual edits remain subject to form coordinates, control types, and text length limits; read the full state from `applied` after each successful edit.

```json
{"type":"Computer","request":{"action":"manual","operation":{"kind":"set_text","target":"private","text":"Checked locally"}}}
```

The user may send `finish`. On normal completion—including when the provider finishes the task—the server sends the final form via `ended` and disconnects. Close the local session on `error` or disconnect. Disconnecting discards the sandbox; reconnecting requires fresh consent, a new form, and new scope declarations.

```json
{"type":"Computer","request":{"action":"finish"}}
```

See the [form contract](../../crates/nuo-protocol/src/computer.rs), the [standalone example](../../examples/computer-use/README.md), and the [provider interface](../../../nuo-server-local/docs/how-to/provider-plugins.md#controlled-computer-use).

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
