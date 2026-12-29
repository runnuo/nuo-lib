# Inventory Relay

Two independently installed ABI 4 workflows share a change notification in one session. A local signal wakes [Inventory signal](../../crates/nuo-app-sdk/examples/stock_signal.rs). The [follow-up workflow](../../crates/nuo-app-sdk/examples/stock_follow.rs) uses the key `stock-a1` to decide whether to request a local stock check. The server supplies the source plan ID, attempt, timestamp and changed keys. It keeps the upstream summary, URL, state and report out of the guest's change input.

| Source reply | Published finding | Follow-up when the finding changes |
| --- | --- | --- |
| `low` or `stocked` | `stock-a1`, high priority | Ask `explore` for an independent `ready` or `hold` decision. |
| `note` | `bulletin`, normal priority | Consume the change without a model call. Preserve previous state. |
| `quiet` | None | Save the source report only. |
| Anything else | None | Fail the source attempt and retain its previous state. |

The answers and example URLs are synthetic. This example performs no stock adjustment or purchasing operation.

## Reproduce the tests

From `nuo-lib`, use [sibling development workspaces](../../conformance/README.md), Rust with the `wasm32-unknown-unknown` target, Python 3 and cargo-nextest.

```sh
pkg="$(mktemp -d)/inventory-relay"
python3 -B examples/events/stage.py "$pkg"
export NUO_TEST_EVENTS_EXT="$pkg"
(cd ../nuo-server-local && cargo nextest run --locked -p nuo-server --test e2e \
  --profile e2e --run-ignored only --no-tests fail -E 'test(/^schedules::events::/)')
```

The nine process tests run real local daemons with a loopback provider. They inspect model requests, retained findings, attempt journals and inbox receipts. To verify the scenario gate, run the two suites below. They also include other scenarios.

```sh
python3 -B -m conformance --suite protocol --suite server --require events=L3
```

## Install the pair manually

Use a disposable local instance with a configured model, matching `nuo-server` and `nuo` binaries, and a saved thread that permits the `explore` role. Keep the same instance home for every command. A live model can incur charges. The automated tests above provide deterministic readings.

Use the staged directory from the previous section. Check each verification digest against the `sha256` from the corresponding installation.

```sh
nuo-server plugin verify "$pkg/source" --cases "$pkg/source/cases.json"
nuo-server app install "$pkg/source"
nuo-server plugin verify "$pkg/follower" --cases "$pkg/follower/cases.json"
nuo-server app install "$pkg/follower"
```

With the daemon stopped, merge these two plans into the instance's `server.toml`. Replace `THREAD_ID` twice with the same full session ID, and set `SOURCE_DIGEST` and `FOLLOWER_DIGEST` to the respective installed hashes. If the file already has a `[collaboration]` table, include `explore` in its existing spawn list. Use fresh schedule IDs in the disposable instance. The guest expects the source ID `stock-feed`.

```toml
[collaboration]
spawn = ["explore"]

[[schedules]]
id = "stock-feed"
session = "THREAD_ID"
role = "explore"
prompt = "inventory item A1 in the warehouse"
on_event = "inventory"
cooldown_secs = 1
max_runs = 12
tracking = { notify = "high" }

[schedules.app]
id = "stock-signal"
sha256 = "SOURCE_DIGEST"
state_version = 1
max_tasks = 1

[[schedules]]
id = "stock-check"
session = "THREAD_ID"
role = "explore"
prompt = "inventory item A1 at the local counter"
on_change = "stock-feed"
cooldown_secs = 1
max_runs = 12

[schedules.app]
id = "stock-follow"
sha256 = "FOLLOWER_DIGEST"
state_version = 1
max_tasks = 1
```

## Trigger a check and inspect delivery

Send the signal while the daemon is offline. The response includes `accepted` and an opaque token. Start the daemon for the same instance, for example with `nuo-server --port 0` in another terminal. Wait for each eligible plan to finish its attempt before inspecting the results.

```sh
nuo-server schedule emit inventory restock-1
# Start the daemon, then inspect the two attempts.
nuo-server schedule show stock-feed
nuo-server schedule show stock-check
nuo-server schedule inbox
```

With `low` followed by `ready`, the source records one change. The follower's first `history` entry refers to `{"change":1}` and `app.state` holds `{"source_attempt":1,"status":"ready"}`. The inbox still contains the source alert. After reviewing it, acknowledge the actual source attempt shown in the inbox.

```sh
nuo-server schedule ack stock-feed 1
nuo-server schedule inbox
nuo-server schedule emit inventory restock-1
nuo-server schedule emit inventory restock-2
```

The repeated ID returns `accepted=false` with the latest token. The new ID requests a fresh reading. An unchanged finding yields `changed=0` and no additional follow-up. A new reading of `stocked` changes the same key and triggers another independent check.

## Delivery rules

- Topics retain the last 64 distinct producer IDs for duplicate detection. A burst can collapse into one check. Subscribers see the latest eligible change after downtime or cooldown.
- Each follower records consumption with its attempt **before** dispatch. A skipped, failed or interrupted check consumes the event. Restarting the daemon cannot retry that claim. A new change can trigger a new attempt.
- `schedule ack` advances the owner's read position for real retained alerts. It cannot hide newer alerts, advance a follower's cursor or undo an earlier claim.
- Subscriptions require tracking, the same session and live grants along the chain. If the selected findings change during a check, the host discards its stale result. Already dispatched work can still incur charges.

See [change inputs](../../docs/reference/app-v2.md#optional-change-input) and the [server guide](../../../nuo-server-local/docs/how-to/scout-events.md) for the host contract.
