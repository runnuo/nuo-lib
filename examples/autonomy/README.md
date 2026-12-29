# Release Watch

Release Watch checks a release candidate twice in one scheduled attempt. The local owner decides whether to run the second check and then whether to retain both readings. Each check calls `explore` once. The [ABI 4 guest](../../crates/nuo-app-sdk/examples/release_watch.rs) accepts only `green`, `amber` or `red`. The second prompt uses the original objective and leaves out the first answer.

| Question | Choice | Result |
| --- | --- | --- |
| Baseline review | `Stop` | Finish with one check and preserve the previous state. |
| Baseline review | `Recheck` | Request a fresh reading and wait for a second decision. |
| Final review | `Discard` | Finish with two checks and preserve the previous state. |
| Final review | `Keep` | Store both readings in workflow state. |

This example exercises recovery and accounting. Model responses are illustrative. No option authorizes a deployment or an external write.

## Run the automated example

Use the [sibling development checkouts](../../conformance/README.md), Rust with `wasm32-unknown-unknown`, Python 3 and cargo-nextest. From `nuo-lib`, build the standalone workflow in a new directory and run the eight process tests against isolated instances.

```sh
pkg="$(mktemp -d)/release-watch"
python3 -B examples/autonomy/stage.py "$pkg"
export NUO_TEST_AUTONOMY_EXT="$pkg"
(cd ../nuo-server-local && cargo nextest run --locked -p nuo-server --test e2e \
  --profile e2e --run-ignored only --no-tests fail -E 'test(/^schedules::autonomy::/)')
```

A loopback provider returns `amber` and then `green`. The tests count both provider requests and charges in the server ledger. The synthetic cost is 14 nano-USD per completed check. The first charge exhausts a 14 nano-USD budget. With 28 nano-USD, both checks can finish. Only `Keep` records `{"baseline":"amber","follow_up":"green"}`.

For the scenario gate, run both suites. They include other scenarios as well.

```sh
python3 -B -m conformance --suite protocol --suite server --require autonomy=L3
```

## Try the owner commands

Use the staged package above, a disposable local instance and matching `nuo-server` and `nuo` binaries. Choose a configured model and an existing user thread. Manual checks can incur provider charges.

```sh
nuo-server plugin verify "$pkg" --cases "$pkg/cases.json"
nuo-server app install "$pkg"
```

Connect to the local daemon as its owner. Use the installed workflow's `sha256` for `DIGEST` and the saved session ID for `THREAD_ID`. Review the [preset](example.toml), role, two-task limit and five-minute response window. Repeat the setup command with the returned `confirm` value as `SETUP_ID`.

```sh
nuo action --setup DIGEST watch-example THREAD_ID --json --set plan.human_wait_secs=300
nuo action --setup DIGEST watch-example THREAD_ID --json --set plan.human_wait_secs=300 --apply SETUP_ID
nuo action watch-example run watch-1
nuo action --manage watch-example --json
```

Wait for `Baseline review`. Use `wait.id` for `FIRST_ID` and the answer preview's `confirm` value for `FIRST_TOKEN`. To test recovery, restart the disposable daemon while the question is open and check that its ID and expiry are unchanged before answering.

```sh
nuo action --manage watch-example --json answer --set wait=FIRST_ID --set choice=Recheck
nuo action --manage watch-example --json answer --set wait=FIRST_ID --set choice=Recheck --apply FIRST_TOKEN
nuo action --manage watch-example --json
```

Wait for `Final review` and read both values. Use the new question ID and confirmation token for this step.

```sh
nuo action --manage watch-example --json answer --set wait=SECOND_ID --set choice=Keep
nuo action --manage watch-example --json answer --set wait=SECOND_ID --set choice=Keep --apply SECOND_TOKEN
nuo-server schedule show watch-example
```

Wait for `finished` and check `last_outcome`, `attempts`, `app.state` and `app.charges`. The successful path has one attempt and two settled tasks. If the model produces an invalid status, the workflow fails and keeps the previous state. For a different choice, preview and confirm the new value with its own token.

## Recovery rules

- Each question gets its own ID. An optional `cycle_timeout_secs` limits both waits to the original cycle deadline. Restarting cannot extend it.
- The host checks the live plan, grants and expiry before resuming. An expired or revoked wait is terminal for this attempt. Restoring permissions cannot revive it.
- A crash during an outstanding model request leaves the charge incomplete. The daemon records an interrupted attempt and avoids a second dispatch. Inspect the ledger before considering new work.
- The example assumes private, trusted host storage. See [durable waits](../../docs/reference/durable-workflows.md) for confirmation, storage and upgrade behavior.
