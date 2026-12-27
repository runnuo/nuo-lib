# ADR-0038 · Durable workflow decisions and effect receipts

Accepted 2026-12-26. Extends [ADR-0037](0037-delegated-tools-and-workflow-data.md).

## Context

An application can ask an operator to select an option. A scheduled execution
can outlive its connection, its process and the permissions it started with.
A second problem arises when an external system commits a write and the
process dies before the local success record reaches storage.

## Decision

| Owner | Responsibility |
| --- | --- |
| `nuo-protocol::workflow` | Validate a bounded, time-limited question, resolve an exact answer, define an approval and its legal effect transitions. The domain takes explicit times and has no OS or database dependency. |
| `nuo-host::workflow` | Implement a local effect journal with cross-process exclusion, private atomic storage and outcome reconciliation. |
| Execution host | Authenticate the caller, establish scope and live policy, save a continuation with its budget in the same transaction as the pending question, and consume an answer through a conditional update. |
| Target adapter | Bind the actual operation to its approved input, forward the original idempotency key, verify the target's postcondition and report uncertainty when evidence is missing. |
| Clients | Show the current question, proposed answer and consequences. Match previews to requests and refuse stale confirmations. |

The owner can opt into persistent waits per plan. Existing autonomous plans
keep the immediate unsuccessful receipt. A question ID is public correlation
data. Selecting a label cannot authorize a write. Existing guest tools retain
their read-only boundary.

The effect journal stores a versioned record per logical operation. The
approval binds the identity, principal, typed request, current policy context,
expiry and expected target digest. Dispatch requires an authenticated host
decision and a durable transition to `Uncertain` before the call. An adapter
can settle that state against the original target. A new dispatch always
requires a new decision after a definitive rejection. The journal does not
reopen an uncertain claim.

## Consequences

An interrupted request can need manual investigation. This cost prevents an
automatic retry after an ambiguous remote commit. A local file lock coordinates
processes sharing the same journal. A distributed host needs equivalent
transactional storage and downstream idempotency. Persistent snapshots must
be treated as private user data. See the [adapter guide](../reference/durable-workflows.md)
for storage, recovery and acceptance tests.
