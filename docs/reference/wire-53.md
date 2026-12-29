# Wire 53 onboarding guide

See [Wire 54](wire-54.md) for the current protocol.

## Upgrading from Wire 52

Update Server, CLI, Desktop and any external clients together. Stop the old
daemon before starting the replacement. Preserve the session database and let
the daemon renew its discovery record. Earlier handshakes receive
`protocol_mismatch`. The product version remains diagnostic.

Wire 53 adds two required fields to `SkillInfo`, introduces the session request
`ToggleSkill` and the private control `preview_skill`, and replaces the three
MCP status fields `connected`, `disabled` and `failure` with a single
`state`. Exhaustive Rust consumers must handle the new requests. No new
transport or envelope is required.

## Establishing a connection

- Locate the local [discovery record](../../crates/nuo-protocol/src/discovery.rs) with `nuo-server --print-discovery-path`. Verify the PID, available process birth markers, and that `protocol` is `53`. Connect to native IPC via `local_endpoint` and safeguard the discovery record.
- Each native IPC frame consists of a 4-byte big-endian unsigned length followed by that many bytes of UTF-8 JSON. Length excludes the prefix and is capped at 64 MiB. Close the connection on invalid lengths or truncated frames.
- Each WebSocket text message carries one JSON object. Use WSS for remote hosts; plaintext is permitted only on loopback IPs. Authenticate with `Authorization: Bearer <token>` or subprotocol `bearer.<token>`, and never put tokens in URLs or logs. Long-lived connections should answer `Ping` frames and detect liveness loss. Even when authenticated over loopback, plugin management, controlled forms, and voice operations require local owner IPC.
- Send `Hello` as the first frame. Choose `Interactive` or `Autonomous` according to interactive capability. Both sides must share the exact [protocol version](../../crates/nuo-protocol/src/version.rs); product version is diagnostic only. The example below is for a connection that does not subscribe to monitoring.

```json
{"type":"Hello","protocol":53,"posture":"Interactive"}
```

The first reply must be `ServerHello` or `Error`. On error, preserve the error code and close the connection. If the server is still initializing, keep reading `Monitor.ServerPhaseChanged` until `Ready` or `Reloading` before issuing application requests. Close the connection on `Failed` or `Draining`.

## Skills and MCP

Subscribe to a thread and wait for readiness. Use the granted thread ID and
discard responses for retired generations. Read the inventory with a thread
request. These examples show independent frames for a subscribed thread.

```json
{"type":"Request","thread_id":"t","request":"QueryThreadContext"}
{"type":"Request","thread_id":"t","request":{"ToggleSkill":{"name":"review","enabled":false}}}
{"type":"Request","thread_id":"t","request":{"ToggleMcpServer":{"name":"docs","enabled":true}}}
{"type":"Request","thread_id":"t","request":{"ReconnectMcpServer":{"name":"docs"}}}
{"type":"Request","thread_id":"t","request":{"ToggleTool":{"name":"mcp__docs__lookup","enabled":false}}}
```

`ThreadContext` contains the current skills, tools and MCP servers. Refresh the
display from that snapshot after each change. Changes can also come from
another client. A session toggle leaves configuration and grants intact.

- A skill's `enabled` is effective availability. A true `session_disabled`
  identifies a denial the owner can undo. Quarantined or policy-blocked skills
  cannot be enabled by a session toggle. Offer a mention only for an enabled,
  non-quarantined skill with `allow_implicit_invocation` and a name the
  [mention grammar](../../crates/nuo-protocol/src/mention.rs) accepts.
- An MCP server has `name`, `tool_names` and `state`. Valid states are
  `"connecting"`, `"connected"`, `"disabled"` and an object such as
  `{"failed":"trust_required"}`. The other failure values are `timeout` and
  `unavailable`. Match a tool by its exact canonical name and its
  `mcp:<server>` source. Separate per-tool enablement from connection state.

Skill toggles and previews require local owner IPC. Request a preview by
exact name using the connection that subscribed to the thread.

```json
{"type":"Control","request_id":7,"request":{"verb":"preview_skill","thread_id":"t","name":"review"}}
```

Match the `ControlReply` by request ID. On success, decode its payload as a
JSON string containing `name`, `body` and `truncated`. Render as untrusted
plain text only. The body excludes frontmatter and is capped at 16 KiB of
UTF-8. Do not persist it or convert it into a message. The owner can request
a preview only for a currently loadable skill. A stale or unknown name,
ineligible skill or missing subscription produces a refusal.

## Other sessions and verification

The [server reference](../../../nuo-server-local/docs/reference/wire-protocol.md)
covers framing and verification. The previous guide still describes the
unchanged [form messages](wire-52.md#controlled-forms),
[voice stream](wire-52.md#bidirectional-voice),
[monitoring](wire-52.md#threads-and-monitoring) and
[thread routing](wire-52.md#thread-concurrency-and-failure). Always send
the Wire 53 handshake shown above.
