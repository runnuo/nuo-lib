# Scheduled Release-Note Patrol with Standalone Roles

[release-patrol](plugin.toml) contains two read-only roles that are not bound to any workspace. The [observer](agents/observer/agent.toml) checks the compiler and toolchain domains separately, and the [reviewer](agents/reviewer/agent.toml) reconciles conflicting or stale observations and writes the report. Neither role has tool permissions; they process only owner-supplied release notes and evidence handed over by the host. URLs in the example serve as citations—the roles never fetch web pages.

## Run local acceptance first

Run from the `nuo-lib` root directory. Requires sibling checkouts of `nuo-server-local`, `nuo-cli-local`, and `nuo-agent`, plus the [Server suite build dependencies](../../conformance/README.md). The tests use a temporary instance and a loopback model, requiring no real model keys:

```sh
python3 -B -m conformance --suite server --require monitoring=L3
```

## Install and activate roles

Manual testing requires a running local instance with a working model connection; real models may incur charges. Keep `NUO_HOME` pointing to that instance for all commands below. From the `nuo-lib` root directory, copy the three manifests into a new directory. The package contains no schedules, credentials, or grants:

```sh
pkg="$(mktemp -d)/release-patrol"
python3 -B examples/monitoring/stage.py "$pkg"
nuo-server plugin check "$pkg"
nuo-server plugin install "$pkg"
```

Verify that the check and install digests match, replace `DIGEST` with the full digest, and run:

```sh
nuo-server plugin activate DIGEST agents observer
nuo-server plugin activate DIGEST agents reviewer
nuo-server plugin list --json
nuo thread ls --json
```

In `entries`, locate the two items where `origin.extension` is `release-patrol` and `origin.revision` equals that digest, and extract each role's runtime `id` (`nx-…`) by `origin.member`. Choose a developer session that has completed at least one turn and is permitted to spawn subagents, and record its full session ID.

## Pause before enabling

Merge the configuration below into the server's `server.toml`. Replace `OBSERVER_ID` and `REVIEWER_ID` with the runtime IDs and `THREAD_ID` with the session ID. If `[collaboration]` already exists, append both role IDs to its existing `spawn` list while keeping other grants intact. Grants apply to the entire instance, so run examples in an isolated instance:

```toml
[collaboration]
spawn = ["OBSERVER_ID", "REVIEWER_ID"]

[[schedules]]
id = "release-check"
enabled = false
session = "THREAD_ID"
role = "REVIEWER_ID"
prompt = "Release note at https://example.org/releases/1.2 (sample). The compiler accepts edition 2024. The formatter supports edition 2024. Use key edition-2024 for the shared finding that both components support edition 2024. Report any uncertainty."
every_secs = 60
max_runs = 7
tracking = { notify = "all" }

[schedules.team]
scouts = [
    { domain = "compiler", role = "OBSERVER_ID" },
    { domain = "tools", role = "OBSERVER_ID" },
]

[schedules.team.patrol]
runs_per_cycle = 4
recheck_after_secs = 30
```

First run `nuo-server schedule show release-check` to confirm `state` is `paused` and that the session and roles are correct. Changing `enabled` to `true` starts the first cycle. Subsequent cycles fall due every 60 seconds, and evidence older than 30 seconds can be rechecked by the reviewer in later cycles. Rechecking the same static note validates only the existing material and does not prove that an external release changed.

Each cycle allows at most 4 task attempts—two for the initial scouts and at least one reserved for writing the report. The schedule allows at most 7 attempts in total and will not start a new cycle when fewer than 3 attempts remain. Cancelled, failed, and interrupted attempts also count against the budget, and a single attempt may issue multiple model requests. See [patrol clock and cost rules](../../../nuo-server-local/docs/how-to/scout-patrols.md).

```sh
nuo-server schedule show release-check
nuo-server schedule inbox
```

Inspect `next_due`, `attempts`, `team.cycles`, and `team.knowledge`. Restart the server and inspect again—already-settled attempts must not be re-executed. The inbox links reports by schedule ID and attempt number.

To **pause this schedule**, set `enabled = false`. To **revoke dispatch permission**, remove both runtime IDs from `[collaboration].spawn` while preserving other roles. For a schedule that is still enabled and unfinished, confirm after reload that `state` becomes `blocked`. Content already sent to a model cannot be retracted. Use a new schedule ID whenever changing the patrol target, clock, or budget.

To **revoke only the reviewer**, run `nuo-server plugin revoke agent REVIEWER_ID` and confirm with `nuo-server plugin list --json` that its `admission` is `revoked`. Other roles keep their dispatch grants. If the schedule tries to ask the reviewer to synthesize a report, the server refuses to send evidence to the model and marks that attempt as failed. After verifying the package contents, run `nuo-server plugin approve agent REVIEWER_ID` to return this confined role to `not_required`; previously failed attempts are not automatically retried.
