# Review a replenishment plan

[Reorder Desk](plugin.toml) recommends how many units of sample item `A1`
to replenish. It has no purchasing or write action. The same ABI 4
[workflow](workflows/reorder-plan/plugin.toml) runs on demand and on a schedule.

1. The [counter](agents/counter/agent.toml) supplies a read-only tool call.
   The [stock reader](../../crates/nuo-tool-sdk/examples/stock_reader.rs)
   displays `Stock checked` and returns `{"available":17}` as structured data.
2. The [decision function](../../crates/nuo-app-sdk/examples/reorder_plan.rs)
   verifies the role, tool, success flag, artifact shape and quantity. It
   recomputes the shortfall from the receipt on every step. At a target of 15,
   it returns `A1: no reorder needed` without calling a child model.
3. At the default target of 20, the [planner](agents/planner/agent.toml) must
   return exactly `reorder 3`. Only then does the [reviewer](agents/reviewer/agent.toml)
   receive the validated quantities and proposal. An exact `approved` reply
   produces `A1: reorder 3 units`. Both roles have empty tool lists.

The optional `target` setting accepts an integer from 1 to 1,000,000.
Invalid settings or receipts, a different proposal or a refusal fail the run.
A model's approval in this example is only a check on the recommendation.

## Run the local acceptance tests

From the `nuo-lib` root, prepare the [workspace dependencies](../../conformance/README.md#verified-workspace-combination)
including the `wasm32-unknown-unknown` Rust target. These commands use synthetic
inventory and a loopback provider. No live account or API key is required.

```sh
cargo nextest run --locked -p nuo-app-sdk --test reorder_plan --profile integration
python3 -B -m conformance --suite contracts --suite protocol --suite agent --suite server --require workflow=L3
```

The first command checks the guest decisions. The second also runs the other
checks in the selected suites. It stages the binaries, starts fresh instances,
installs the extension, and uses real CLI and server processes.

## Install in a test instance

Manual trials require a configured model that supports tool calls and can
incur charges. Use an isolated test instance with a running server. Build
from `nuo-lib` into a new directory.

```sh
pkg="$(mktemp -d)/reorder-desk"
python3 -B examples/workflow/stage.py "$pkg"
nuo-server plugin check "$pkg"
nuo-server plugin install "$pkg"
```

Replace `EXTENSION_DIGEST` below with the `digest` from the check.

```sh
nuo-server plugin activate EXTENSION_DIGEST tools stock-reader
nuo-server plugin activate EXTENSION_DIGEST agents coordinator
nuo-server plugin activate EXTENSION_DIGEST agents counter
nuo-server plugin activate EXTENSION_DIGEST agents planner
nuo-server plugin activate EXTENSION_DIGEST agents reviewer
nuo-server plugin activate EXTENSION_DIGEST workflows reorder-plan
nuo-server plugin list --json
```

Find the `entries` whose `origin.extension` is `reorder-desk` and whose
`origin.revision` matches the extension digest. Use their `id` values for
`READER_ID` (stock-reader), `COORDINATOR_ID`, `COUNTER_ID`, `PLANNER_ID` and
`REVIEWER_ID`. For `WORKFLOW_DIGEST` use the separate `bundles[].digest`
where `manifest.id` is `reorder-plan` and `manifest.origin.revision` matches
the same extension. Recheck these values after each upgrade.

Review the native reader before running `nuo-server plugin approve tool READER_ID`.
It uses plain stdio under the host account. Role confinement does not provide
OS-level isolation for this executable.

Merge the following grants into the instance's `server.toml` and restart the
test server. Preserve any unrelated entries. The [coordinator](agents/coordinator/agent.toml)
must hold the lookup permission to delegate it.

```toml
[collaboration]
spawn = ["COUNTER_ID", "PLANNER_ID", "REVIEWER_ID"]
workflows = ["WORKFLOW_DIGEST"]
delegated_tools = ["COUNTER_ID/READER_ID/lookup_stock"]
```

## Run on demand

```sh
nuo --headless --role COORDINATOR_ID --json -p 'Use run_workflow with workflow reorder-plan, objective Check A1, settings.target 20 and max_tasks 2. Return the report.'
```

Look for the `run_workflow` call, its result and the `session_init` event's
`session_id`. The deterministic lookup uses a separate tool allowance. A
one-task cap lets the planner run but leaves no capacity for review.
A live model may choose different arguments or replies. The
[interactive tests](../../../nuo-server-local/tests/e2e/schedules/workflow/interactive.rs)
check the actual model requests and the final tool receipt.

## Run once on a schedule

Append this initially disabled plan to the same instance. Replace `SESSION_ID`
with the coordinator session ID. Review the selected model and pricing before
setting `enabled = true`. A due plan can start immediately.

```toml
[[schedules]]
id = "reorder"
session = "SESSION_ID"
role = "PLANNER_ID"
prompt = "Prepare an A1 reorder plan."
enabled = false
every_secs = 60
max_runs = 1

[schedules.app]
id = "reorder-plan"
sha256 = "WORKFLOW_DIGEST"
state_version = 1
delegates = ["COUNTER_ID", "REVIEWER_ID"]
max_tasks = 2
```

Inspect `nuo-server schedule show reorder`. On success, `app.state` contains
`{"available":17,"target":20,"reorder":3}`. Review the revision, tool count,
task count and charges. The [scheduled tests](../../../nuo-server-local/tests/e2e/schedules/workflow/scheduled.rs)
use an explicit synthetic price card and `max_cost_nano_usd`. At 14 nano-USD
per model step, a budget of 28 permits both steps and a budget of 14 stops
after planning. Use prices appropriate to your provider for a live trial.

For interactive calls, withdrawing the workflow grant blocks further dispatch
and prevents publishing a success report. A second installed revision makes
a name-only grant ambiguous. An exact digest continues to select its own
revision. Scheduled work has its own pinned configuration and must be paused
or disabled separately.
