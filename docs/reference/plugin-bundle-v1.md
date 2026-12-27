# Orchestration plugin package v1

For ABI 3 read-only calls and ABI 4 structured tool receipts, see [delegated tools](delegated-tools.md).
For ABI 4 owner forms in scheduled workflows, see [durable workflows](durable-workflows.md#requesting-a-set-of-fields)
and the [dispatch example](../../examples/application-ui/README.md).

The portable contract lives in `nuo_protocol::plugin::bundle`. A package
provides a decision module and named host actions. It can include role
templates and one paused schedule preset. Clients need only the protocol
and view types. The host implements admission, execution and storage.

## Files

A minimal `plugin.toml` beside an import-free `app.wasm` looks like this.

```toml
schema_version = 1
id = "audit"
name = "Audit"
version = "1.0.0"
description = "Inspect an audit run and report its status."

[orchestration]
abi = 2
state_version = 1
agents = ["explore"]

[[actions]]
id = "inspect"
title = "Inspect run"
operation = "status"
```

Use UTF-8 TOML. Unknown manifest fields are errors. IDs use the role ID
grammar with a 48-byte limit. Names and action titles are trimmed, nonempty,
control-free strings up to 96 bytes. Versions follow the [shared package contract](extension-metadata.md)
and use SemVer. Declare 1–8 distinct roles, a positive
state version and 1–16 actions with distinct IDs. The guest follows
[decision ABI 2](app-v2.md). Set `orchestration.change_keys` to opt into
change inputs, and `orchestration.receipt_diagnostics` to opt into
host-attested receipt statuses and observation timestamps.

At the top level, `agent_templates` may list a subset of the declared
roles. Each requires a confined, inline `agents/<id>/agent.toml`. Set
`preset = true` to include `example.toml`. It must contain one disabled
schedule with session `REPLACE_SESSION`, a 64-zero digest, matching identity,
state and roles, and no remote grants. Each template manifest or preset is limited to
64 KiB. Changing any declared asset changes the host-computed revision.
Treat the digest as opaque. The host checks the bytes again on load.
Installing a revision never makes its templates active.

## Orchestration strategies

The optional `orchestration.strategy` selects one implementation. The
default `wasm` requires `app.wasm`. Set `pipeline` or `parallel` for a
data-only package. Omit the binary and keep `change_keys` and
`receipt_diagnostics` disabled for
both. All three use ABI 2 events, ordered receipts and host validation.

* Pipeline requests one agent at a time in declaration order. Each agent
  receives the objective. After the first step the prompt also includes
  the previous answer as untrusted JSON text. The final answer is the report.
* Parallel submits the objective to all listed agents as one batch.
  The report is an array of receipts in declaration order. The host can
  serialize requests under budget or concurrency limits.

Both built-ins require enough remaining tasks to complete the group.
A missing or empty answer fails the cycle. Neither publishes findings.
The caller must allow all recipients to see their assigned data.

Legacy v1 bundles can still use `role_templates`, `roles` and
`roles/<id>/role.toml`. Wire v1 retains the old field spellings. A source
directory must choose one layout. Changing paths creates a new digest.
See [the Agent migration](../adr/0032-agent-definitions.md).

## Control requests

* `ListExtensionActions` returns a JSON array of bindings. Each carries
  `schedule`, `revision` (digest and manifest) and `can_trigger`. The
  manifest in a remote binding is filtered to shared actions. It cannot
  serve as a package manifest for reinstallation. Use `Binding::available`
  to hide triggers while unavailable.
* `InvokeExtension` carries an invocation with schedule, digest and action
  ID. Supply an event ID only for a trigger. A result is a `UiView` with a
  plain-text fallback. Treat text as data. A stale binding can fail even
  after discovery succeeds. Refresh before offering another action.
* `status` shows state and attempts. `report` returns the most recent
  retained detail for the revision, including failure details. When the
  workflow commits a host-verified `structured_report`, `report` renders it
  as a structured `UiView` (with source provenance, verification status,
  receipt diagnostics, and a consistent plain-text fallback). Plain-text and
  legacy reports continue to return a text view. `trigger`
  requests processing through the schedule's dedicated topic. Reuse the
  event ID on retry within the host's deduplication window. Acceptance
  does not imply completion.

The server owns all grants. Local owner IPC can manage revisions.
Authenticated network clients share a plan's explicit `remote_actions`
allowlist. Anonymous connections have no action access. Sharing any action
also discloses the schedule ID and package metadata. Sharing a report can
expose content. Sharing a trigger can incur costs. No manifest can grant
these rights. Clients must never fall back to executing the guest locally.

## Owner runtime snapshot

A local binding can carry an optional `runtime` object. Older servers omit
it. Network catalogs always omit it, including when the owner shares every
action. Missing data means diagnostics are unavailable. Clients must not
infer zero usage or a healthy workflow from absence.

The authoritative types are in
[`plugin::runtime`](../../crates/nuo-protocol/src/plugin/runtime.rs).
A sample represents one schedule. Its totals and latest outcome span
compatible revision changes. The binding digest identifies the currently
mounted package. Report access still checks the revision separately.

* `state`, `attempts`, `max_runs`, `active_since`, `last_outcome` and
  `last_finished` describe the latest durable observation. For `conflict`
  or `unavailable`, ignore counters and resolve the diagnostic first.
* `eligible_at` reflects the clock or event cooldown including failure
  delays. `backoff_until` records an active failure delay. A watching plan
  still requires a signal or change. `signal_pending` is sampled separately
  for watching signal topics and can change during discovery. Null means
  no observation. No signal ID crosses this boundary.
* `usage` counts tasks, requests, tokens and cost in nano-USD. When
  `incomplete` is true, recorded cost is partial. The optional lifetime
  limit is `max_cost_nano_usd`. At most four `recent_tasks` appear in
  reverse admission order. Concurrent completion order can differ.
  Missing task outcomes or timings are unknown. Read diagnostics and
  missing prices are bounded fields. Model answers, role names, URLs,
  private state and raw errors are excluded from the runtime object.

Discovery never reserves a run. The server checks grants and schedule
state again on invocation. After an uncertain trigger response, reuse
the event ID or refresh before choosing whether to request new work.

## Workflow prerequisites

Owner snapshots can include `runtime.readiness`. Older servers omit it.
Absence means no assessment. The [wire types](../../crates/nuo-protocol/src/plugin/readiness.rs)
define the closed diagnostic codes and shared plain-text guidance.

| Field | Meaning |
| --- | --- |
| `parent` | `saved` checks the durable user thread only. `hosted` also checks the live spawn gate and tool selection. Other results identify missing, unsuitable or unavailable parents. |
| `default_route` | The server default connection, model, credential readiness and locally known availability. A parent can use another route. |
| `issues` | At most 16 distinct findings with a stable `code` and relevant agent, package, tool, action or admission status. |
| `truncated` | More findings were omitted. Recheck after resolving the visible ones. |

A configured default route gives no assurance of network access, quota or
provider acceptance. Empty findings do not authorize execution. A workflow
may commit without spawning an agent. The scheduler still rechecks all
applicable permissions when a child actually starts.

Clients should keep uncertain checks visible, especially for saved
threads. A remote binding never contains this snapshot. A local client
must discard it when switching backends.

## Owner setup for manual workflows

The optional `setup_workflow` control verb is restricted to local owner IPC.
Its `request` contains the installed workflow `digest`, a fresh `schedule` ID,
a saved user `session` and optional `prompt` and `confirm` strings. A workflow
must supply a preset and a trigger action. The host owns trigger selection,
agent grants and storage. Plugins receive no configuration write capability.

Omit `confirm` for a preview. The `SetupReview` payload includes the proposed
plan, new server-wide grants, readiness, limits and simulated decision kind.
The host can evaluate one bounded decision without dispatch or checkpointing.
A null confirmation on a preview means creation is blocked. Live agent and
tool snapshot warnings can remain until the parent reloads.

Repeat the inputs with the review ID as `confirm`. The host rechecks the
installed revision, configuration and dependencies. The ID binds the review
to those inputs and conveys no authority. Success returns `applied = true`
with the generated manual topic. Execution requires a separate trigger.
Hosts must keep review payloads private and exclude them from shared catalogs.

## Declarative workflow inputs

A workflow with a preset can declare up to 16 editable keys under `inputs`
in `plugin.toml`. Each key names an existing entry in the preset's
`schedules.app.settings`. Keys and column names start with a lowercase ASCII
letter and contain up to 48 lowercase letters, digits or underscores.
The top-level key `plan` belongs to the host. Labels are plain text up to
96 bytes. Never put credentials in presets or settings.

```toml
[inputs.ttl_secs]
kind = "integer"
label = "Evidence lifetime in seconds"
min = 60
max = 31536000

[inputs.sources]
kind = "records"
label = "Source count"
min = 1
max = 7

[inputs.sources.columns.url]
label = "Public HTTPS page"
max_bytes = 2048
page = true
```

- `boolean` accepts `true` or `false`. An `integer` requires inclusive signed
  64-bit `min` and `max`. A `text` field requires `max_bytes` from 1 to 4096.
- A `list` field declares a bounded string array (`max_items` 1–32,
  `max_bytes` 1–4096) addressed via `KEY.count` and one-based `KEY.1..=KEY.n`.
- One `records` group may define 1–8 rows and 1–8 text columns. Every row
  must contain exactly those columns. Use nonempty, trimmed text without
  control characters. At most one column can set `page = true`. Its values
  in row order must equal the preset's complete approved page list. On
  creation the host rebuilds this list and checks distinct public HTTPS URLs.
- The owner inventory includes `input_defaults` on each applicable revision.
  The optional `values` map in `WorkflowSetup` carries string overrides.
  Keys are scalar names, `GROUP.count` or `GROUP.1.COLUMN` with one-based rows.
  Supply every column for new rows. Shrinking removes trailing rows and
  their page access. Unknown keys and overrides for inactive rows fail.
- The server also accepts `plan.max_runs`, `plan.max_tasks`,
  `plan.max_cost_nano_usd`, `plan.cooldown_secs` and `plan.notify`.
  Existing spending caps can only be tightened. These are owner controls.
  A manifest cannot request grants or select another trigger through inputs.

Use the same values for preview and confirmation. Plans already created
retain their settings across changes to the packaged defaults.

## Manage a configured workflow

The owner-only control verb `manage_workflow` accepts a `request` with a
`schedule` ID and an `operation` of `view`, `pause`, `edit`, `resume` or
`archive`. Only edit accepts nonempty `values`. Reuse the setup fields and
optionally specify `plan.prompt` and `plan.every_secs`. A periodic plan
requires a lifetime spending cap. Clock identity is fixed by the first
durable claim. An edit never resumes a plan.

Every mutation returns a proposed change before it can be applied. Repeat
the same request with the returned `confirm` value. The `ChangeReview`
contains the pre-change runtime, plan text, proposed text where applicable,
notices, retained run summaries and an `applied` flag. Read again after a
write to see the new state. Only view includes retained report text. Treat
it as untrusted output. An archived record has no current plan text. Never
expose management payloads over shared action discovery.

## Query retained history, diff cycles, and export evidence

The owner-only control verb `query_workflow_history` (`ControlRequest::QueryWorkflowHistory`)
is restricted to local owner IPC. It reads the unified hot (`Record.history`,
10 runs) and bounded cold archive (`schedule:archive:v1:`, up to 200 runs)
timeline for active or archived workflows:

- `search` filters retained runs by optional fact `key`, `status`, cycle range
  (`from_cycle..=to_cycle`), and `limit` (1–50).
- `diff` computes a deterministic `WorkflowReportDiff` (`added`, `changed`,
  `removed`, `status_changed`) between two retained structured cycles (or the
  two newest structured cycles by default).
- `export` renders a permission-filtered Markdown or JSON document solely from
  validated, sanitized structured reports and diffs. It supports
  `verified_only` filtering, reports range capping via `truncated`, and
  excludes session IDs, credentials, cost/usage charges, internal `app.state`,
  raw unstructured text reports, and `owner_only` entries (such as unapproved
  discovery nominations or private owner feedback). Remote shared
  `Operation::Report` actions apply the same `owner_only` projection via
  `WorkflowReport::public_view()`.
