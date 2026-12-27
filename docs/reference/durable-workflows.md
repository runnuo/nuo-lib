# Durable waits and write operations

When a workflow needs a person to make a choice, use `Action::AwaitHuman` in ABI 3 or 4.
To write local configuration or submit an order to an external system, the host also requires an independent write approval.
A user selecting a label produces only a reply receipt and never expands Agent or tool permissions.

## Start from a runnable example

The [draft review plugin](../../examples/human-review/README.md) first drafts text with one model call and then asks the user for a decision.
Choosing `Keep` stores the draft in the workflow's current state. The example provides WASM source, a preset, offline cases, and complete installation commands.

[Release Watch](../../examples/autonomy/README.md) uses two owner decisions in a single attempt. The first can authorize a second check within the existing task and spending limits. The second can save both readings. Each question has a distinct ID and both share the original cycle deadline when one is configured.

Over a local management connection, setting `plan.human_wait_secs=300` allows each question to wait up to five minutes.
Accepted values range from 1 to 86400 seconds; use `off` when editing to disable waits. Hand-written schedules can configure `human_wait_secs = 300` under `[schedules.app]`. The overall `cycle_timeout_secs` takes precedence in bounding remaining time.
When omitted, background schedules stay unattended and immediately return `ok = false` without fabricating consent.

```sh
nuo action --manage draft
nuo action --manage draft answer --set wait=WAIT_ID --set choice=Keep
nuo action --manage draft answer --set wait=WAIT_ID --set choice=Keep --apply REVIEW_ID
```

`WAIT_ID` comes from the pending question for the current cycle, and `REVIEW_ID` comes from the reply preview. To cancel, use `cancel-wait` without `choice`; preview and confirmation are still required. Cancellation terminates the current attempt while retaining incurred usage. Desktop's local daemon mode provides the same controls. Remote connections and standalone mode without a scheduling host do not expose local approval entry points.

## Requesting a set of fields

Scheduled workflows on ABI 4 can return `Action::AwaitForm { prompt, header, fields }`.
The [dispatch application plugin](../../examples/application-ui/README.md) demonstrates text, integer, and choice fields.
The plugin only declares the fields. The host generates the wait ID and deadline, and the client renders input controls and confirmation buttons.
Waits reuse the `plan.human_wait_secs` setting. Interactive tool entry points do not accept durable forms.

- Each form has 1 to 8 required fields. Keys match `[a-z][a-z0-9_]{0,31}` and labels are at most 96 UTF-8 bytes. Keys and labels are each unique.
- `text` takes `max_bytes` from 1 to 512; values cannot be empty or have leading or trailing whitespace. `integer` carries a canonical base-10 integer string within range (`3` is valid, `03` is not). `choice` selects one exact value from 2 to 8 distinct options. Field values forbid control characters and bidirectional text control characters.
- The local owner previews with `submit-form`, passing `wait=ID` and each `field.KEY=VALUE`. Confirmation must match the preview request. To cancel, preview `cancel-wait` separately. Confirmation grants no additional permissions.
- On resume, a successful `human` receipt supplies `human_form`, a string map with the `field.` prefix stripped. Plugins validate against their original declaration with `valid_form_values`. Receipts carry neither confirmation tokens, wait IDs, nor single-choice replies. Form values enter local storage and may appear in shared reports; never collect secrets.

Plain choices on older ABIs keep their original encoding. When upgrading the Rust SDK, add `human_form: None` to explicitly constructed `Receipt` literals and handle `Action::AwaitForm` in exhaustive matches. Upgrade both the host and answering clients before using forms.

## Checking replies in clients

Compare setup replies against the submitted `WorkflowSetup` with `SetupReview::matches_reply_at`. Before enabling apply, call `can_apply_at` again with the current time.
The digest, readiness and approval must all be valid. Current journal IDs require an expiry. Older 64-character lowercase hex approvals may omit it.
The host checks the plan and grants again when it receives the confirmation.

Use `ChangeReview::matches_wait_reply_at` for answers, form submissions and cancellations.
A preview requires a waiting plan, a matching request, and a question open from its issue time up to, but excluding, its deadline.
An applied reply has no pending wait or confirmation token. Clear the local preview and refresh.
If the response is missing or stale, inspect the plan before retrying.

## How hosts persist waits

[Shared domain types](../../crates/nuo-protocol/src/workflow.rs) handle decisions only; clocks and durable state belong to the host.

1. Validate 2 to 4 distinct options, text limits, and expiry with `HumanWait::new`, or validate field declarations and expiry with `HumanWait::new_form`. Every prompt gets its own ID.
2. In a single atomic update, save the question alongside the event, receipts, budget, task counter, plan version, and evidence references required to resume.
   Release execution permits only after commit succeeds. Display questions and options only to operators authorized to answer, and avoid logging full events.
3. On confirmation, check current identity, authorization, version, question, and answer. Call `resolve` for choices, or `form_values` and `validate_submission` for forms. Use compare-and-swap on the storage version so concurrent replies, cancellations, and expirations yield exactly one outcome. IDs are for correlation and never substitute for authentication.
4. When resuming the original task, recheck deadlines, origin, and permissions. Consume the recorded answer while preserving prior cost and attempt counts.
   Persist new reservations before dispatching new requests. Crashes may replay pure computation, but already-dispatched tasks must never be re-sent as a result.

The Nuo scheduler checks that the event and the human receipt fit the guest input limit before accepting an answer. If the combined event is too large, the owner can still cancel. The stored binding covers the selected label or submitted form values as well as the question and continuation.

**Upgrade behavior.** Pending questions and confirmed forms keep their existing bindings. Earlier versions saved confirmed labels without binding them to the continuation. If an upgrade finds such a choice awaiting consumption, it cancels that attempt and retains its existing charges. Let a confirmed choice finish before upgrading when possible.

Drafts and existing receipts live in local durable storage while waiting. Use durable waits only for content suitable for the host's data retention policy.
The host is responsible for protecting storage directories, authentication, and concurrency control. Structural validation cannot stop a process with database write access from tampering with stored data.

## Integrating approval-gated side effects

The [approval state machine](../../crates/nuo-protocol/src/workflow/effect.rs) defines operation identity and state transitions.
The [file journal](../../crates/nuo-host/src/workflow.rs) provides local cross-process locking, atomic replacement, and fsync durability.
Other storage adapters may run the same transitions inside database transactions. Multi-machine deployments must share a single durable record across all executors.

| Stage | Host action | Failure handling |
| --- | --- | --- |
| Preview | Allocate a UUID for one logical operation. Bind authenticated principal, action name, full parameters, target, and policy version with `Intent::new`. Register expected outcome digest and expiry via `Approval::issue`, then call journal `issue`. | Reusing an ID cannot overwrite an existing record. |
| Confirm | Reconstruct the request and policy from trusted sources, verify the user's confirmation, and call `dispatch`. | Mismatched parameters, context, target digest, or deadline blocks dispatch. |
| Dispatch | Persist `Uncertain` to the journal first. The adapter uses the original UUID as the target idempotency key, executes once, and reads the actual outcome digest. | Disconnects, write errors, crashes, and digest mismatches must never trigger automatic retry. |
| Reconcile | `reconcile` reads the target system using the original request and original ID. Read-only check; never invokes write functions. | Transitions to `Applied` when success is proven, `NotApplied` with definitive proof of non-execution, and stays `Uncertain` otherwise. |
| Revoke | `revoke` cancels only approvals that have not been dispatched. | Already-dispatched operations require reconciliation or a separately approved compensation. |

Put the target endpoint and resource, tenant, originating plugin revision and full operation parameters in the stable request. Put changeable authorization policy in the context. A policy change blocks a new dispatch while still allowing the host to reconcile against the original target. Use deterministically encodable JSON for both.
Sort object keys and preserve array order. Use exact canonical representations such as integer minor currency units.
Derive expected outcome digests from business fields that can be read back independently from the target. Timeouts, missing local records, or transient query errors are not proof of non-execution.
The target must correctly enforce idempotency keys and consistent reads. A local journal alone cannot guarantee exactly-once execution against an external service.

The journal stores only operation ID, digests, expiry, and state. Keep it in a host-private durable directory alongside its lock file, and never reuse an ID while the target could still replay an earlier operation. The current file implementation does not automatically prune entries.
`Action::Tool` exposed to guests remains restricted to authorized read-only calls. Native tools run under the host account.

The server uses this journal for workflow preset writes. Approval previews expire after about 15 minutes.
The journal reports an expiry and a clock reading before issuance separately. Neither error consumes the preview.
While holding the write lock, the host revalidates configuration and permissions and checks the final file digest. Resubmitting an already-succeeded operation explicitly reports that it has already been applied.
If a previous write ended in an uncertain state, retrying the same confirmation request reconciles the configuration first. If the content does not match, it stays uncertain and requires inspecting the target.
This mechanism does not affect live authorization in ordinary conversations, nor does it grant guests direct access to external write interfaces.

The [Order Desk example](../../examples/business/README.md) uses a separate local owner program. Under a reference lock it calls `Approval::check_claim` to recognize an unchanged preview without renewing it. Dispatch rechecks the live plan, draft and expiry under the appropriate locks. A read-only query by the original UUID can settle a lost receipt after the plan is removed. The example keeps plaintext snapshots in private storage alongside the journal to reconstruct the original request.

## Verification

[Host integration tests](../../crates/nuo-host/tests/integration/main.rs) include runnable tests for concurrent dispatch, lost file-write receipts, and a loopback order service disconnecting after accepting an order. You can run only the shared library tests:

```sh
cargo nextest run --locked -p nuo-protocol -p nuo-host -E 'test(workflow::) | binary_id(=nuo-host::integration)'
```

With the [sibling workspaces](../../conformance/README.md) present, verify real plugins, server restarts, and receipts across both clients:

```sh
python3 -B -m conformance --all --require-all L3
```
