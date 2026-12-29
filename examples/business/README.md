# Order Desk

A local owner records an order draft in an installed ABI 4 workflow, reviews the exact purchase and decides whether to submit it to a simulated SQLite order system. Confirming the form saves the draft. Only the separate owner program can submit it.

The [WASM guest](../../crates/nuo-app-sdk/examples/order_draft.rs) has no write tool. The [owner program](../../crates/nuo-host/examples/order_approval.rs) and [simulated target](order_target.py) run under your account outside the package. Use a disposable local instance, trusted binaries and synthetic data. No real purchasing service is involved.

## Run the acceptance tests

From `nuo-lib`, use the [sibling development workspaces](../../conformance/README.md), Rust with `wasm32-unknown-unknown`, cargo-nextest and Python 3 with SQLite.

```sh
python3 -B -m unittest discover -s conformance -p test_order_target.py
python3 -B -m conformance --suite contracts --suite protocol --suite server --require business=L3
```

The tests use isolated instances and a loopback model to create a parent session. The workflow completes the draft with zero model tasks. To run just the ten process tests, stage a fresh copy and pass its parent directory to the server suite.

```sh
pkg="$(mktemp -d)/order-desk"
python3 -B examples/business/stage.py "$pkg"
export NUO_TEST_BUSINESS_EXT="$pkg"
(cd ../nuo-server-local && cargo nextest run --locked -p nuo-server --test e2e \
  --profile e2e --run-ignored only --no-tests fail -E 'test(/^schedules::business::/)')
```

## Record a draft manually

Use the staged `pkg` above. Keep the same local instance, user and data directory for all commands. Put the matching `nuo-server` and `nuo` binaries on your trusted `PATH`, or set `NUO_ORDER_SERVER` and `NUO_ORDER_CLI` to their absolute paths for the owner program. Install only `workflow/`. Keep `owner/` private and separate from all model tools.

```sh
nuo-server plugin verify "$pkg/workflow" --cases "$pkg/workflow/cases.json"
nuo-server app install "$pkg/workflow"
```

Connect to the local daemon as its owner with a default model configured and a saved user thread. Replace `DIGEST` with the installed workflow's `sha256` and `THREAD_ID` with that session ID. Check the paused, one-run [preset](example.toml), role and five-minute form window in the preview. Replace `SETUP_ID` with its `confirm` value.

```sh
nuo action --setup DIGEST order-example THREAD_ID --json --set plan.human_wait_secs=300
nuo action --setup DIGEST order-example THREAD_ID --json --set plan.human_wait_secs=300 --apply SETUP_ID
nuo action order-example run order-1
nuo action --manage order-example --json
```

Wait for `wait.id` and use it as `WAIT_ID`. The reference is `PO-` and six ASCII digits. The SKU must be `A1` or `B2` and the quantity must be an integer from 1 through 100. Review the form and repeat the exact request with its `confirm` value as `FORM_ID`.

```sh
nuo action --manage order-example --json submit-form --set wait=WAIT_ID \
  --set field.reference=PO-000017 --set field.sku=A1 --set field.units=3
nuo action --manage order-example --json submit-form --set wait=WAIT_ID \
  --set field.reference=PO-000017 --set field.sku=A1 --set field.units=3 --apply FORM_ID
nuo-server schedule show order-example
```

Wait for `finished` and `succeeded`. Inspect `app.state` and the installed revision. There is still no order in the target.

## Decide on submission

```sh
owner="$pkg/owner/order_approval"
"$owner" preview order-example DIGEST
```

Review the returned plan, session, attempt, revision, completion time, target path, order and expiry. Use the returned `id` as `ID`. Repeating an unchanged preview returns the same ID without extending its 15-minute deadline. Run **one** of the following commands for that decision.

```sh
"$owner" apply ID
# Or cancel a pending decision, including an expired one.
"$owner" revoke ID
```

The adapter reads the finished schedule and live owner review again before dispatch. An upgraded plan cannot authorize submission of a draft from an earlier revision. The journal records `uncertain` before calling the peer. The target deduplicates by approval UUID and enforces a unique applied order per business reference.

## Recover a lost reply

To simulate a dropped reply, use the first command below **instead of** the normal apply command on a pending approval. The command exits unsuccessfully after the target commits. Keep the original ID.

```sh
NUO_ORDER_DEMO_FAULT=lost-ack "$owner" apply ID
"$owner" status ID
"$owner" reconcile ID
"$owner" status ID
```

`status` reads the local record. `reconcile` looks up the original ID in the same target and checks the exact order, even if the plan has since been removed. It never sends a new purchase.

| State | Owner action |
| --- | --- |
| `pending` | Apply before expiry or revoke and request a new preview. |
| `uncertain` | Reconcile. A missing row, unavailable target or mismatched receipt leaves submission blocked. |
| `applied` | Retain the receipt. Duplicate submission is blocked. |
| `not_applied` | The target recorded a definitive rejection for this ID. A new approval is needed to submit. |
| `revoked` | Request a new preview if the order is still wanted. |

The instance data directory contains `order-demo/` with private draft snapshots, a reference index, approval journal and `orders.sqlite3`. Drafts and orders contain plaintext. Preserve the directory while decisions are outstanding. The example assumes a trusted local owner and private storage. It cannot protect against a process that can replace the adapter, journal or target. A production service needs its own authentication, stable idempotency keys, retention and authoritative lookup guarantees. See [durable writes](../../docs/reference/durable-workflows.md#integrating-approval-gated-side-effects).
