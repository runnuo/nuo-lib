# Record a Dispatch Request with a Native Form

[dispatch-form](../../crates/nuo-app-sdk/examples/dispatch_form.rs) is an ABI 4 WASM workflow.
It requests a team name, unit count, and priority. After confirmation, the workflow writes all three values into its state and generates a shared report.
This example does not call a model, place orders, or ship goods. Field values are stored locally and may appear in process arguments, command history, and reports—use test data only.

## Build and offline verification

Run from the `nuo-lib` root directory with a version of `nuo-server` matching the SDK. The staging script requires that the target directory does not already exist:

```sh
rustup target add wasm32-unknown-unknown
export NUO_TEST_APPLICATION_UI_EXT="$(mktemp -d)/dispatch-form"
python3 -B examples/application-ui/stage.py "$NUO_TEST_APPLICATION_UI_EXT"
nuo-server plugin verify "$NUO_TEST_APPLICATION_UI_EXT" --cases "$NUO_TEST_APPLICATION_UI_EXT/cases.json"
```

The [offline test cases](cases.json) verify the form declaration, submitted values, and rejection of model replies masquerading as human input.

## Try it locally

Install the example into a local instance and manage it over owner IPC. First configure a default model route and save a regular user session.
Replace `DIGEST` with the workflow digest listed by `nuo action --setup` and `THREAD_ID` with the session ID.
Inspect the `explore` grant and budget in the preview before confirming with the returned `SETUP_ID`:

```sh
nuo-server app install "$NUO_TEST_APPLICATION_UI_EXT"
nuo action --setup
nuo action --setup DIGEST dispatch-example THREAD_ID --set plan.human_wait_secs=300
nuo action --setup DIGEST dispatch-example THREAD_ID --set plan.human_wait_secs=300 --apply SETUP_ID
nuo action --inspect dispatch-example
nuo action dispatch-example run dispatch-1
nuo action --manage dispatch-example
```

At install time, the [preset](example.toml) is disabled. The setup commands above create a manually triggered schedule with a five-minute wait window.
`run` queues a task. If the form does not appear immediately, run the final manage command again shortly afterward.
The schedule runs at most once; to try again, start from setup with an unused plan ID.

### Submit via CLI

Replace `WAIT_ID` with the active wait ID. Check the team, units, priority, and wait ID in the preview,
then confirm using the `REVIEW_ID` returned by that preview. Changing any value requires a fresh preview:

```sh
nuo action --manage dispatch-example submit-form --set wait=WAIT_ID \
  --set field.team=Orchid --set field.units=3 --set field.priority=Urgent
nuo action --manage dispatch-example submit-form --set wait=WAIT_ID \
  --set field.team=Orchid --set field.units=3 --set field.priority=Urgent --apply REVIEW_ID
nuo action --manage dispatch-example
```

Once the run completes, history should display `Dispatch 3 units to Orchid (Urgent)`. The workflow resumes asynchronously after submission; if the report has not appeared yet, check again shortly.
To cancel instead, preview `nuo action --manage dispatch-example cancel-wait --set wait=WAIT_ID`,
then repeat the command with that preview's own token via `--apply REVIEW_ID`. Forms that have already been answered, cancelled, or expired cannot be submitted again.

### Submit via Desktop

Before submitting, you can also connect Desktop in Client mode to the same local daemon. Open **Plugins → Workflows → Manage**,
fill in `Team` and `Units`, and select `Priority`. Click **Review submission**, verify each value, and click
**Confirm submission**. Use **Back to plan** to go back and edit. CLI and Desktop share the same wait ID; confirm in only one client.

## Automated verification

Keep the environment variable set above and run in a Unix environment configured with sibling workspaces and local development dependencies.
The tests create their own temporary instance and do not require the manual installation steps above:

```sh
(cd ../nuo-server-local && cargo nextest run --locked -p nuo-server --test e2e \
  --profile e2e --run-ignored only --no-tests fail -E 'test(schedules::app::form::)')
```

The process tests use a real Server and CLI to check the plugin digest, preset preview and confirmation, manual triggering, form and history persistence across restarts, remote rejection, field tampering,
duplicate submission, and expiration. The temporary instance uses a loopback model service and confirms that form submission issues no additional model requests.
For full cross-client acceptance criteria, see the [scenario documentation](../../conformance/README.md#application-forms).
