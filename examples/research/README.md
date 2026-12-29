# Verify Release Notes Across Two Sources

[source-review](plugin.toml) supports two workflows. When you only need to compare announcement and migration excerpts already in hand, use the investigation team. When you need to verify primary web text, use the [source-audit workflow](workflows/source-audit/plugin.toml). The two paths provide different levels of evidence:

| Path | Inputs and checks | What it establishes |
| --- | --- | --- |
| Investigation team | The [investigator](agents/investigator/agent.toml) examines the two excerpts separately; the [reviewer](agents/reviewer/agent.toml) independently checks each disagreement | Which corrections are supported by the supplied text and which remain disputed. Neither role has tool permissions. |
| Quote verification | The [reader](agents/reader/agent.toml) calls `read_url` for each source, the host verifies the read receipts, the [workflow](../../crates/nuo-app-sdk/examples/source_audit.rs) compares both quotes, and the reviewer can reject verification | That both specified sources contain the exact same text. This check does not prove authorship or factual accuracy of the material itself. |

## Re-run locally

Run from the `nuo-lib` root directory with sibling development workspaces and [Server suite dependencies](../../conformance/README.md#verified-workspace-combination). All six research cases run against a temporary instance, a loopback model, and synthetic materials. The audit workflow uses a separate [offline web tool](../../../nuo-server-local/tests/e2e/schedules/reader.rs), never accesses the public internet, and needs no real model keys:

```sh
rustup target add wasm32-unknown-unknown
python3 -B -m conformance --suite protocol --suite server --require research=L3
```

## Install the research packages

Manual testing requires a working model and a running local server; model calls may incur charges. Use a dedicated instance and keep `NUO_HOME` consistent across commands. From the `nuo-lib` root directory, stage the manifests and compiled WASM into a new directory:

```sh
pkg="$(mktemp -d)/source-review"
python3 -B examples/research/stage.py "$pkg"
nuo-server plugin check "$pkg"
nuo-server plugin install "$pkg"
```

Confirm that the check and install digests match, then replace `REVISION` with the full extension digest. Activate the investigator and reviewer and list existing sessions in the instance:

```sh
nuo-server plugin activate REVISION agents investigator
nuo-server plugin activate REVISION agents reviewer
nuo-server plugin list --json
nuo thread ls --json
```

Choose a developer session that has completed at least one turn and is permitted to spawn subagents, and record its full `THREAD_ID`. In `entries`, locate the roles by `origin.extension = source-review`, `origin.revision`, and `origin.member`, and record each runtime `id`.

## Compare two conflicting descriptions

Merge the schedule below into the server's `server.toml`, replacing the session ID and both runtime role IDs. If `[collaboration]` already exists, append both IDs to its existing `spawn` list while keeping other grants intact:

```toml
[collaboration]
spawn = ["INVESTIGATOR_ID", "REVIEWER_ID"]

[[schedules]]
id = "research"
enabled = false
session = "THREAD_ID"
role = "REVIEWER_ID"
prompt = """
Compare the default format (key format) and old format removal date (key removal).
Announcement (https://example.org/announcement): default v2, removal in June.
Migration guide (https://example.org/migration): correction to the default only, now v3. Removal in July.
Use only these supplied excerpts. Leave any unresolved dates open.
"""
max_runs = 5
tracking = { notify = "all" }

[schedules.team]
scouts = [
    { domain = "announcement", role = "INVESTIGATOR_ID" },
    { domain = "migration", role = "INVESTIGATOR_ID" },
]
```

Run `nuo-server schedule show research` first to confirm `paused`, the roles, and the budget, then set `enabled = true`. Five attempts cover two initial scouts, two reviews, and one synthesis. Re-check `team.board` and `nuo-server schedule inbox`. The correction applies only to the default format and cannot resolve the legacy-format removal month. See [team investigation rules](../../../nuo-server-local/docs/how-to/scout-teams.md).

## Verify both primary sources

Separately install, audit, and approve the `web` package providing `read_url`, and confirm that the parent session may use it. Actual network reach is controlled by the tool and its configuration; the workflow accepts only receipts matching its assigned URLs. Installing the research package never approves the web tool automatically:

```sh
nuo-server plugin activate REVISION agents reader
nuo-server plugin activate REVISION workflows source-audit
nuo-server plugin list --json
```

In `bundles`, find the entry whose `manifest.origin.member` is `source-audit` and whose origin digest matches, then use that entry's own `digest` as `WORKFLOW_DIGEST`. The `.example` URLs in the [preset](workflows/source-audit/example.toml) are for offline demos only. For live testing, replace `URL_ONE` and `URL_TWO` below with two readable public HTTPS pages on distinct lowercase hostnames without ports or userinfo, and replace `publisher-one` and `publisher-two` with verified distinct publisher identifiers using only lowercase letters, digits, or hyphens. Mirrors cannot serve as independent sources:

```sh
nuo action --setup WORKFLOW_DIGEST audit THREAD_ID --json \
  --set sources.1.url=URL_ONE --set sources.1.publisher=publisher-one \
  --set sources.2.url=URL_TWO --set sources.2.publisher=publisher-two
```

The default question in the preview asks which version of the format is the default. After checking both sources, role grants, session, and budget, repeat the command with `--apply CONFIRM`, replacing `CONFIRM` with the `confirm` token from the preview. The schedule permits up to three manual runs spaced at least one second apart, with up to three model subagent tasks per cycle (each task may make multiple model requests):

```sh
nuo action audit run r1
nuo action --manage audit --json
nuo action audit report
nuo action --history audit --key default-format
nuo action --export audit --format json --from 1 --to 1 --verified-only
```

Wait for the cycle to settle before inspecting the report. Use a fresh event ID such as `r2` for subsequent runs, and pass explicit start/end cycles when exporting multiple cycles:

- `verified` requires two valid reads, verbatim quotes matching their assigned URLs, exact agreement between both texts, and verbatim confirmation by the reviewer (the reviewer cannot substitute the version identifier).
- `conflict` preserves both disagreeing primary texts. Missing tool calls, unverifiable quotes, mismatched sources, or a rejected review yield `unverified`. `--verified-only` export fails if the requested range contains no verified conclusions.
- If the previous cycle was verified, the question and sources are unchanged, and both pieces of evidence are under 300 seconds old at the start of the new cycle, the workflow first re-reads both pages directly. If both digests are unchanged, it reuses the conclusion once—preserving `evidence_cycle` and `observed_at` without calling the model again. Any page change, question change, or expired reuse window triggers a fresh investigation.

See the [workflow guide](../../../nuo-server-local/docs/how-to/apps.md#check-the-original-evidence-cycle) for additional controls and history-export rules.
