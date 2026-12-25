# Nuo agent communication protocol v1

A **role** describes how to construct or configure an agent. A live **agent**
has one opaque InstanceId for its lifetime. Switching the role of that object
retains its identity. Reconstructing it, including after restart, creates a new
identity. A **session** owns durable history and a stable routing address.
A **task** identifies work. One session may execute many tasks. One role may
be shared by any number of live instances.

## Interchange

The [reference codec](../../crates/nuo-protocol/src/acp/mod.rs) accepts one
UTF-8 JSON value per message, at most 1,048,576 bytes, with exactly two frame
members. Set `protocol` to `nuo.acp/1` and put an
[envelope](../../crates/nuo-protocol/src/acp/envelope.rs) in `envelope`.
Reject unknown frame versions, unsupported intents and malformed addresses.
Use the [delegation fixture](../../crates/nuo-protocol/src/acp/delegate-v1.json)
as a language-independent example. JSON object order and whitespace are immaterial.

Required envelope fields are `id` (fresh UUID), `source`, `target`,
`created_at` (UTC timestamp) and `intent` (snake_case `type` and its
typed `payload`). [Payload definitions](../../crates/nuo-protocol/src/acp/intent.rs)
and [channel records](../../crates/nuo-protocol/src/acp/channel/message.rs)
define v1 field names, defaults and variants. Use metadata for optional
hints. A breaking shape or semantic change requires a new frame version.

- Address exactly one recipient. The canonical local durable address is
  `agent://local/session/{session}`. The ephemeral address is
  `agent://local/instance/{uuid}`. The optional envelope `instance_id`
  identifies a sending node. A manifest can advertise the live agent ID
  in metadata. Discovery never grants permission to contact the endpoint.
- A reply uses a new ID, reverses the endpoints and correlates to the request
  ID. Check the peer as well as the correlation. Use `parent_id` for lineage.
  Acknowledgements and progress leave a delegation open. Resolve or reject
  settles it. Cancel or steer only within an existing authorization.
- Enforce the remaining hop budget on every hand-off. Enforce stricter
  local deadlines and quotas independently. Validate the authenticated
  source, current grants and scope before dispatch. A decoded frame alone
  provides neither sender authentication nor replay protection.

## Composition

| Mode | Authority and lifetime |
| --- | --- |
| Spawn | A host authorizes a template and owns the child's cancellation and registration. A call handle expires on settlement. No peer link is implied. |
| Peer or hub | Directed links between existing sessions allow delegate, query and reply. Reciprocal initiation requires both directions. |
| Group | Channel membership controls posting, notification and board actions. Task claims operate on explicitly posted work. |
| Pipeline or contract net | Coordinators compose authorized links. Bids and selection cannot broaden grants. |

A host may implement local calls without serializing them. A transport carrying
ACP v1 uses the frame above. Spawn admission, application execution, remote
transport discovery and provider access remain host responsibilities.
