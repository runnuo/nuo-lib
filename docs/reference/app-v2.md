# Nuo decision application ABI 2

ABI 2 retains the [ABI 1](app-v1.md) package framing, WASM exports, sandbox
limits, event fields, receipts, single run and direct read. Both the [package](plugin-bundle-v1.md) orchestration block (legacy `app.toml`)
and the event must declare ABI 2. A host must reject unsupported manifest
versions and mismatched events. The host still supports ABI 1 guests but
rejects batch actions or nonempty publication from those guests.

## Independent tasks

```json
{"action":"batch","runs":[
  {"role":"explore","prompt":"Check correctness"},
  {"role":"explore","prompt":"Check test coverage"}
]}
```

Send 1 to remaining tasks. Every prompt must be nonblank and at most 32 KiB.
All roles must be declared. The 96 KiB maximum applies to the whole action.
A malformed or unauthorized member rejects the complete action before the
first reservation. A batch cannot contain nested batches, reads or commits.

The host may serialize the entire batch. Model cost limits require sequential
admission so the next child sees settled spending. Otherwise the host can use
spare schedule permits. A wave reserves its task count before dispatch.
The next decision receives one receipt per member in submission order.
A failed child yields an empty answer and observation. An interrupted,
revoked or over-budget wave can end the cycle without a further decision.
Consumed reservations are never replayed. A crash during a model wave marks
usage incomplete even if some children had already finished.

## Optional change publication

```json
{"action":"commit","state":{"last":"1.0"},"report":"Release observed",
 "success":true,"findings":[
  {"key":"release","summary":"1.0","url":"https://example.org/releases","priority":"normal"}
 ]}
```

Omitting findings is equivalent to an empty array. Only successful commits
may include findings. Publishing requires owner-enabled tracking. With tracking
off, the host discards the findings and keeps the private report and state.
Tracking validates up to 12 distinct findings, at most 12 KiB of encoded
changes. Keys use 1–96 lowercase ASCII letters, digits, dots, hyphens or
underscores and start with a letter or digit. Use a nonempty summary of up to
768 bytes after whitespace normalization, an HTTP(S) URL of at most 2,048
bytes and priority low, normal or high. Invalid tracked output rejects
the application state update as well.

The host compares summaries and URLs by key against a 64-entry window.
Priority alone cannot create an update. Only the explicit validated changes
are eligible for downstream subscriptions and the owner inbox. Reports and
opaque state are never parsed for implied changes. Publication is not a
certificate of accuracy. The application determines what evidence it requires.

## Optional change input

A guest declares `change_keys = true` in the orchestration declaration to accept this optional
event member. An absent declaration means false. ABI 1 cannot opt in.
The host omits the member for other triggers and rejects delivery to a
guest that did not opt in. Older strict ABI 2 readers keep their original
event shape.

```json
{"change":{"source":"upstream","attempt":7,"at":1798156800,"keys":["version"]}}
```

The source schedule ID and its attempt identify the selected committed
update. The timestamp is Unix time in seconds. Keys are the eligible
finding keys from that update. They are untrusted selectors. Compare them
with local policy before starting work. The host supplies no upstream
summary, URL, report, state or authorization through this member.
A consumer can receive only the latest eligible update. There is no
ordered backlog or guarantee of delivery of every intermediate change.

[Inventory Relay](../../examples/events/README.md) demonstrates this contract
with two installed ABI 4 workflows. Each follower consumes an update when
the host saves the attempt. It can then skip an unrelated key without a
model call. The owner's inbox acknowledgement is a separate operation.

## Optional receipt diagnostics and structured reports

A WASM guest may declare `receipt_diagnostics = true` in the orchestration
declaration to receive host-attested `read_status` and `observed_at` (Unix
seconds) on each `Receipt`. Older strict ABI 2 guests omit this flag and keep
the original receipt shape.

Any ABI 2 guest may include an optional `structured_report` (`version = 1`) on
`Action::Commit` alongside the plain-text `report` string. The host validates
all bounds, identifiers, URLs, digests, cycle identity, and host-attested read
receipts before persisting the structured report per cycle in the schedule
ledger. A failed cycle cannot commit `verified` conclusions, and a guest cannot
attest a fresh `confirmed` read receipt not observed by the host in that cycle.
When present, `Operation::Report` projects the structured report into a bounded
`UiView` with a matching plain-text fallback; plain-text workflows without
`structured_report` keep their original text view.
