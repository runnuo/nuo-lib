# Extension capabilities (`provides`)

For workflows calling custom read-only tools, see [delegated permissions and ABI 4 structured receipts](delegated-tools.md).

An extension is the unit through which users obtain and distribute functionality. One extension can provide multiple capabilities. Hosts infer categories from actual members; manifests have no single `type` field.

| Question | Where it is declared |
| --- | --- |
| What is this extension? | [Shared metadata](extension-metadata.md) |
| What does it provide? | `[provides]` in a composite package, or a standalone member manifest |
| What else does it need? | `[dependencies]` referencing external member IDs |
| Which permissions does it request? | Each member's `[permissions]`, aggregated per member by the host |

## Creating a composite package

```sh
nuo-server plugin init nuo-ext-demo --kind extension --id demo
nuo-server plugin check nuo-ext-demo
```

The template contains one Agent, one sequential workflow, a paused schedule preset, and [pre-release verification cases](extension-verification.md). The default Agent only processes input text and requires no external tools. Directory name, extension ID, and member IDs are independent.

## Composite packages

Scout's root directory contains the following `plugin.toml`:

```toml
schema_version = 2
requires_host = ">=0.0.2, <1"
id = "scout"
name = "Scout"
version = "0.4.0"
description = "Monitor public sources and report changes with supporting evidence."

[provides]
agents = ["scout", "reviewer"]
workflows = ["scout"]

[dependencies]
tools = ["web"]
```

The host derives fixed paths from the group name and ID. Members use their existing protocols and schema versions and can also be published standalone. Declarations use IDs; arbitrary paths, empty composite packages, and duplicate IDs within the same group are rejected. A composite package can contain at most 64 members, with member IDs up to 96 bytes (still subject to stricter member-specific limits). Different groups may share the same ID.

| Group | Member entry point | Purpose |
| --- | --- | --- |
| `agents` | `agents/<id>/agent.toml` (`role.toml` also accepted for compatibility) | Agent definitions |
| `tools` | `tools/<id>/tool.toml` | Reusable tool packages |
| `providers` | `providers/<id>/provider.toml` | Model providers |
| `workflows` | `workflows/<id>/plugin.toml` | [Workflow v1](plugin-bundle-v1.md), including actions and execution strategies |

Composite packages allow only one nesting level. Workflows reference Agent IDs whose definitions are declared in the composite package's `agents` group. Standalone workflow v1 packages continue to support legacy templates. In a tool package, `provides.tools` lists tool call names such as `read_url`. In a composite package, `provides.tools` lists tool package IDs such as `web`.

The root manifest's dependencies must equal the union of all tool packages required by its Agents and all Agents required by its workflows, minus members provided inside the package. The host verifies declaration consistency and does not download dependencies automatically. Required members must still be installed and their grants verified before execution. Permission declarations stay on the owning members to avoid duplication. The root manifest rejects `permissions`, `trusted`, and any other unknown fields.

## Checking and activating

```sh
nuo-server plugin check .
nuo-server plugin pack . --out dist
nuo-server plugin install dist/scout
nuo-server plugin list --json
```

Check and pack receipts contain `metadata`, `provides`, `dependencies`, `permissions`, and `digest`. Permissions are listed under qualified names such as `agents/scout`. The content digests of the root manifest, icon, and all declared members together determine the composite package revision.

Installing stages the composite package as an immutable revision. Over a local owner connection, select the revision from `extensions[]` and pass its digest as `REV` in the commands below. Members can also be activated individually in Desktop under **Server plugins**.

```sh
nuo-server plugin activate "$REV" agents scout
nuo-server plugin activate "$REV" agents reviewer
nuo-server plugin activate "$REV" workflows scout
nuo-server plugin list --json
```

Install external tool packages first (such as `web` for Scout). Activation re-validates the whole package and invokes the normal installation flow from the private staged copy. Same-named members from different extensions or revisions can coexist. Standalone runtime packages appear under `entries[]`, and workflow revisions appear under `bundles[]`. Use the workflow revision digest when creating a schedule. Activation does not automatically approve tools, create sessions, or start schedules.

`nuo-server plugin uninstall revision "$REV"` removes the staged copy while keeping already activated standalone members. Manage those via the normal package or workflow uninstall flows. Replacing an authorized package still requires re-reviewing its content digest.

## Compatibility and binding

The root manifest can declare `requires_host = ">=0.0.2, <1"`, which the host validates against its own SemVer version.
An Agent can bind a specific tool implementation in `agent.toml`:

```toml
[dependencies]
tools = ["web"]

[capabilities]
tools = ["read_url"]

[bindings.tools]
read_url = { package = "web", version = ">=0.0.1, <1" }
```

A binding must declare both the exact call name and the package dependency. Activation checks the package, version range, and exported call name.
At execution time, the host selects only from approved implementations available to the model. If the binding fails validation, the call is disabled.
If multiple mounted packages expose the same call name without an explicit binding, the call is also disabled.
When developers run `plugin tools DIR read_url`, tools inside composite packages are indexed as `<extension-id>/tools/<member-id>`, while standalone packages use the package ID.

Members in each group are identified by `origin.extension`, `origin.revision`, and `origin.member`.
A workflow's `manifest.agent_bindings` maps package-local names to host-assigned runtime IDs.
Schedule presets and grants use runtime IDs, while the WASM guest uses package-local names.
Overwriting an active member in place is forbidden. Remove the workflow first, then its Agents, and finally any tools that are no longer shared.
An explicit forced uninstall skips dependency checks and can leave remaining schedules unable to execute.

To upgrade, activate the new revision side by side and validate it with a new schedule ID while keeping the original workflow, schedule, grants, and external dependencies intact.
To roll back, pause the new schedule and resume the original one. The host does not automatically migrate state or roll back shared external tools.
