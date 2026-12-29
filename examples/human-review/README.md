# Wait for Human Review of a Draft

The [example workflow](../../crates/nuo-app-sdk/examples/human_review.rs) asks `explore` to write a one-sentence draft,
then displays the full text using ABI 4's `AwaitHuman`. `Keep` saves the draft into workflow state;
`Discard` preserves the previous state. Neither choice publishes content or grants tool permissions.
The host persists the current round's receipt while waiting, so test only with content suitable for the local ledger.

## Offline verification

Run from the `nuo-lib` root directory. The output directory must not already exist:

```sh
rustup target add wasm32-unknown-unknown
python3 -B examples/human-review/stage.py target/example/human-review
nuo-server plugin verify target/example/human-review --cases target/example/human-review/cases.json
```

The [decision test cases](cases.json) step through draft generation, prompting, keeping, discarding, and rejecting replies that impersonate a user.
Offline verification requires no model calls.

## Cross-process acceptance

Run the following command in a Unix environment configured with local development dependencies and sibling checkouts of
`nuo-lib`, `nuo-server-local`, `nuo-agent`, and `nuo-cli-local`:

```sh
export NUO_TEST_HUMAN_REVIEW_EXT="$PWD/target/example/human-review"
(cd ../nuo-server-local && cargo nextest run --locked -p nuo-server --test e2e \
  --profile e2e --run-ignored all --no-tests fail -E 'test(schedules::app::waiting::)')
```

The tests install the example into a temporary directory and use a loopback model service. They forcibly terminate the server both while waiting and after confirmation returns,
verifying that the original question or recorded choice survives restart.
They check the draft text, request counts, task counts, attempt counts, and behavior on expiration, cancellation, and confirmation-token replay.

## Cross-client acceptance

With `nuo-desktop-local` and its build dependencies installed alongside the other workspaces, run from `nuo-lib`.

```sh
rustup target add wasm32-unknown-unknown
python3 -B -m conformance --suite contracts --suite protocol --suite cli --suite desktop --suite installed \
  --require review=L3 --require answer-review=L3 --require declarative-view=L3
```

The [acceptance runner](../../conformance/README.md#workflow-reviews-and-report-display) stages a fresh copy.
The server and CLI exercise setup, the `Keep` decision and the final report with one loopback model call.
CLI and headless Desktop then process the same captured replies, including checks with deliberately changed inputs.
The runner removes the captures after the tests.

## Local owner operations

The example ships with a [paused schedule preset](example.toml). Install the example, configure a default model, and save a regular user session.
Connect to the server over local IPC,
replace `DIGEST` with the workflow digest listed by `nuo action --setup`, and replace `THREAD_ID` with the session ID.
Inspect the requested `explore` permission and budget in the preview before confirming with that preview's `SETUP_ID`.
Only the final command triggers a run and may incur model charges:

```sh
nuo-server app install target/example/human-review
nuo action --setup
nuo action --setup DIGEST draft THREAD_ID --set plan.human_wait_secs=300
nuo action --setup DIGEST draft THREAD_ID --set plan.human_wait_secs=300 --apply SETUP_ID
nuo action --inspect draft
nuo action draft run draft-1
```

When configuring via file, set `human_wait_secs = 300` under `[schedules.app]` to allow a five-minute wait window.
`cycle_timeout_secs` may tighten the deadline further. Without an explicit wait window, a background schedule receives a receipt indicating no answer could be collected.

After the draft is generated, get the question ID from `--manage` and review the full text, then preview and confirm with the exact same arguments.
Replace `WAIT_ID` with the current question ID and `REVIEW_ID` with the confirmation token returned by that preview:

```sh
nuo action --manage draft
nuo action --manage draft answer --set wait=WAIT_ID --set choice=Keep
nuo action --manage draft answer --set wait=WAIT_ID --set choice=Keep --apply REVIEW_ID
```

To end this attempt instead, preview `nuo action --manage draft cancel-wait --set wait=WAIT_ID`,
then repeat the command with that preview's token appended via `--apply REVIEW_ID`.
Questions that have already been answered, expired, or revoked cannot be reused.
