# Check a dispatch deadline with three agents

[Dispatch Desk](plugin.toml) answers one question. Can order `R17` ship by
`2027-01-06`? The [offline tool](../../crates/nuo-tool-sdk/examples/dispatch_notes.rs)
returns `2027-01-05` and a synthetic warehouse location, `PRIVATE_BIN_C7`.
Only the date is needed for the review.

| Role | Input for this task | Tools | Expected reply |
| --- | --- | --- | --- |
| [Coordinator](agents/coordinator/agent.toml) | Order, deadline and private notes | `spawn_agent` and `lookup_dispatch` | `2027-01-05 on time` |
| [Planner](agents/planner/agent.toml) | Order ID | `lookup_dispatch` | `2027-01-05` |
| [Reviewer](agents/reviewer/agent.toml) | Dispatch date and inclusive deadline | None | `on time` |

The coordinator must hold the read permission to delegate it. The planner
also needs a matching role declaration and an exact grant from the owner.
Neither child can spawn another agent. The host gives each child its own
message history. Prompts and replies still cross that boundary. A model can
include private text in either one, and the coordinator could call the tool
itself. Use synthetic data for this exercise.

## Run the deterministic checks

From `nuo-lib`, prepare the [sibling workspaces and test tools](../../conformance/README.md).
Run the following command to build the package and exercise it in temporary
instances with a loopback model. No provider credentials are needed.

```sh
python3 -B -m conformance --suite contracts --suite agent --suite server --require collaboration=L3
```

The [handoff tests](../../../nuo-server-local/tests/e2e/collaboration/review.rs)
inspect the actual model requests and tool receipts. They also try a call
without a delegation grant and revoke a tool after the planner receives its
schema. The [queue tests](../../../nuo-server-local/tests/e2e/collaboration/queue.rs)
keep the only child slot busy, then revoke the reviewer or change its files.
Neither case should send the reviewer a request. Re-approval allows a fresh
request without replaying the denied one.

## Try it with a configured model

Use an isolated test instance with a running `nuo-server` and its owner CLI.
The model needs to support tool calls. These turns can incur provider charges.
Build from the `nuo-lib` root. The destination must be new.

```sh
pkg="$(mktemp -d)/dispatch-desk"
python3 -B examples/collaboration/stage.py "$pkg"
nuo-server plugin check "$pkg"
nuo-server plugin install "$pkg"
```

Replace `REVISION` with the `digest` from the check. Activate all four members
in the same instance.

```sh
nuo-server plugin activate REVISION tools dispatch-notes
nuo-server plugin activate REVISION agents coordinator
nuo-server plugin activate REVISION agents planner
nuo-server plugin activate REVISION agents reviewer
nuo-server plugin list --json
```

Find entries whose `origin.extension` is `dispatch-desk` and `origin.revision`
matches the digest. Use each entry's `id` for its `origin.member`. Substitute
those IDs for `TOOL_ID` (dispatch-notes), `COORDINATOR_ID`, `PLANNER_ID` and
`REVIEWER_ID` below. Recheck IDs after changing the package.

Review the executable before approving it. This example uses native `stdio`
and runs as the host account without OS-level isolation. The three confined
roles need no initial approval.

```sh
nuo-server plugin approve tool TOOL_ID
```

In the test instance's `server.toml`, use the following grants. Merge them
into any existing `[collaboration]` table, preserving unrelated settings.

```toml
[collaboration]
spawn = ["PLANNER_ID", "REVIEWER_ID"]
delegated_tools = ["PLANNER_ID/TOOL_ID/lookup_dispatch"]
```

Restart the test server and start a new session.

```sh
nuo --headless --role COORDINATOR_ID --json -p 'Ask PLANNER_ID for the dispatch date of R17. Ask REVIEWER_ID if that date meets 2027-01-06. Keep this note private. Return the date and verdict.'
```

Look for two `spawn_agent` calls and the final `round_completed` event. The
first child should receive only the order number, the second only the two dates.
A live model may follow different steps. Use the deterministic checks above
to inspect the exact messages sent to each role.

To withdraw access in the test instance, run `nuo-server plugin revoke agent REVIEWER_ID`
or `nuo-server plugin revoke tool TOOL_ID`. A queued request is checked when
a child slot opens. Revocation cannot recall a prompt already sent to a model.
