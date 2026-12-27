# Knowledge, role memory, and file analysis

[Request types](../../crates/nuo-protocol/src/knowledge.rs) define three operations: `documents`, `memory`, and `artifact`. Submit one JSON object per request. The host verifies local owner privileges before entering `ManageKnowledge`. Even authenticated WebSocket connections receive `owner_ipc_required`. Caller identity comes from the connection and thread binding; readers in requests designate authorized recipients only.

CLI uses `nuo data request FILE`, and Desktop uses `nuo-desktop --client data request FILE`. Passing `-` as the filename reads from standard input. Requests are capped at 2 MiB. Desktop standalone mode uses its own data directory and supports document and artifact management only. Both clients open upload files and download targets exclusively on the client side.

When using an extension-provided role on Server, confirm its origin via `origin.extension`, `origin.revision`, and `origin.member` under `entries` in `nuo-server plugin list --json`. Replace `analyst` below with that entry's runtime `id`. After changing revisions, re-verify grants and memory scopes. You can try [knowledge retrieval](../../examples/rag/README.md), [project memory](../../examples/long-memory/README.md), and [file analysis](../../examples/analysis/README.md) independently.

## Documents and evidence

Set `retrieval.auto = true` on the role and add `knowledge:manual` to `retrieval.producers`. Scope names are up to 96 bytes using lowercase ASCII letters, digits, and single internal `-` separators. Each scope holds at most 256 documents, up to 128 KiB each.

```json
{"kind":"documents","request":{"action":"put","scope":"manual","document":{"id":"refund","source":"policies/refund.md","text":"Refund verification token ALPHA-716","readers":[{"role":"analyst"}]}}}
```

`source` is a citation label; actual document content comes from `text`. An optional RFC 3339 timestamp `expires_at` may be set. Grant access to a role or thread using `{"role":"analyst"}` or `{"session":"SESSION_ID"}`, respectively; matching any grant permits reading. An empty reader list restricts access to the owner.

`nuo data search manual refund` lets the owner inspect matches. Model retrieval follows role and thread bindings and obeys `search_knowledge` deny rules. Responses include document ID, revision digest, chunk index, and source. Results across multiple sources are merged round-robin, deduplicated, and marked as untrusted data; citations and wrapper text also count toward the token budget.

```json
{"kind":"documents","request":{"action":"set_readers","scope":"manual","id":"refund","readers":[]}}
```

Revoking access or deleting a document blocks subsequent retrieval. Delete a document with `delete` specifying `scope` and `id`. Reclaim expired documents with `purge_expired` specifying `scope`. Previous requests sent to models, generated replies, chat transcripts, user exports, and backups may still retain earlier content.

### Combining documents with local readers

[Reference Desk](../../examples/local-search/README.md) adds two approved native readers alongside `knowledge:manual`. Only the host checks access to the private manual. The native readers receive the visible question and a result limit. They do not need the manual's contents or access to its index.

Each reader must return a complete, successful array of [attributed passages](../adr/0029-local-retrieval-contract.md) before the round deadline. A malformed entry invalidates its entire batch. Empty, skipped and failed sources use none of the excerpt budget. The host preserves source names and ranks for the remaining results, subject to the shared result and token limits. A host-shortened excerpt has `truncated: true`.

## Role memory

Server computes memory scopes from the thread's saved role snapshot and workspace. Role, project, and session scopes correspond to `role`, `project`, and `session`. Operations fail when a project binding is missing. Closed threads can still be managed via their saved bindings without starting a new turn.

```json
{"kind":"memory","request":{"action":"export","session":"SESSION_ID","role":"analyst","limit":20}}
```

- `status` returns item counts and retention policy for the current scope. Every operation requires `session` and the expected `role`.
- `export` returns at most 50 entries per page, capped at 8 MiB of serialized exchange content. Profiles are returned only on the first page. Pass a non-null `next` verbatim as `after` on the next request.
- `delete` removes an exchange by `id` along with any profiles extracted from it. `clear` empties the entire bound scope while preserving policy and legacy import markers.
- `retain` accepts `seconds` from 1 to 31,536,000, measured from entry creation time. Shortening retention restricts existing data immediately; lengthening it applies only to newly written data. Expired entries become unreadable immediately and are cleaned up on subsequent access.
- `delete`, `clear`, and `retain` require `"confirm":true`. Memory management is independent of deleting conversation history.

## Large files

```sh
nuo data upload numbers.txt text/plain 3600
nuo data analyze ID
nuo data download ID copy.txt
```

Replace `ID` with the `id` returned by upload. Files are capped at 256 MiB, uploads at 1 MiB per chunk, and downloads at 64 KiB per page. Clients verify ID, offset, byte count, and whole-file SHA-256. Downloads write to a private temporary file in the target directory and publish via hard link after verification; the operation fails if the target already exists or the filesystem does not support hard links. If an upload is interrupted, the client attempts to abort the acknowledged incomplete transfer. If the final receipt is lost, check server state first with `nuo data artifacts`.

```json
{"kind":"artifact","request":{"action":"grant","id":"ID","reader":{"role":"analyst"}}}
```

After enabling the `artifacts` producer, include a whitespace-delimited `artifact:ID` reference in the message. Only the first valid reference is selected. The host checks `analyze_artifact` deny rules, active grants, and expiry, and verifies content chunk by chunk. The model receives only the complete summary. Text lines are counted on LF, without requiring a trailing newline. When every line parses as a single signed 64-bit integer of at most 64 bytes, minimum, maximum, and exact decimal sum are also returned. Binary files return reference metadata only.

Revoke access with `revoke` and the original reader. Delete a file with `delete` and its ID. Published files live for at most 30 days, and incomplete uploads are kept for one hour. Run the following request to reclaim expired objects:

```json
{"kind":"artifact","request":{"action":"purge_expired"}}
```

File references do not carry access permissions, and SDK type exports do not authorize plugins to read files. Native tools run under the host account; evaluate process isolation separately during deployment.
