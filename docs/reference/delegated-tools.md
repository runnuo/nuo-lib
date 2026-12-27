# Reusing read-only tools in Agents and workflows

The [stock lookup example](../../examples/stock/) contains two Agents, one native tool, and one WASM workflow.
The tool's display text is `Stock checked`, while the quantity appears only in JSON. In normal execution the workflow reports `A1 has 17 units available`. If no trusted tool implementation can be found, the workflow returns a failure rather than substituting a zero balance for missing data.

## Build and offline verification

Requires Python 3, Rust, Cargo, and a host implementing [ADR-0037](../adr/0037-delegated-tools-and-workflow-data.md). Run from the repository root and choose an output directory that does not yet exist.

```sh
rustup target add wasm32-unknown-unknown
python3 examples/stock/stage.py target/example/stock
nuo-server plugin verify target/example/stock --cases target/example/stock/cases.json
```

The script locates the current platform's native executable and WASM binary from Cargo's machine-readable output. Native tools must be built separately for each target platform.
The verify command runs the decision cases and checks declarations and dependencies. It does not execute native tools, connect to models, or modify grants.
Live execution still requires passing the host checks below. In the verification receipt, `package.delegation` lists requests keyed by `agents/<id>`, and `package.bindings` reports the corresponding package and version. Older packages may omit `package.delegation`.

## Tool authors

[stock_reader.rs](../../crates/nuo-tool-sdk/examples/stock_reader.rs) exports `lookup_stock` over stdio v2. The tool declares input and output schemas and returns `ToolOutput::structured("Stock checked", json!({"available": 17}))` at runtime.
Do not place tokens, credentials, or unrelated records in the output. Plugins can persist received data into workflow state or reports.

Native binaries run under the host account's privileges. The OS does not automatically isolate a process just because the manifest declares `confined`.
Approve only audited executables and their digests. The host also checks the package's permission declarations, requiring confinement to be enabled and forbidding `exec` and `fs_write`. `fs_read`, `network`, and `config` may be declared as needed; all values must be booleans, and unknown permissions block delegation. Network reads may send arguments to external services. Only canonical calls that are unaliased, read-only, side-effect-free, require no human interaction, and do not participate in control flow or subtask scheduling are accepted. The scope cannot be execution or collaboration, and path access rules may only allow read or search.
Re-verify trusted digests every time a native tool is republished.

## Agent authors

The snippet below is from [auditor](../../examples/stock/agents/auditor/agent.toml).
The parent Agent must also select the same implementation and be allowed to delegate; see [storekeeper](../../examples/stock/agents/storekeeper/agent.toml).

```toml
[dependencies]
tools = ["stock-reader"]

[capabilities]
tools = ["lookup_stock"]

[bindings.tools.lookup_stock]
package = "stock-reader"
version = "^1"

[delegation]
tools = ["lookup_stock"]
```

`delegation.tools` requests use of the tool only in spawned subtasks. Requests must be exact custom call names that also satisfy capability declarations, package dependencies, and version bindings. Wildcards, built-in tools and aliases, MCP tools, and coordination calls cannot be delegated as custom calls. Omitting this field preserves the existing tool scope. An installed package, a matching name, a prior approval record, or model visibility alone does not grant subtask access.

## Workflow authors

The workflow manifest declares `[orchestration] abi = 4` and compiles with `export_app_v4!`.
[stock_audit.rs](../../crates/nuo-app-sdk/examples/stock_audit.rs) shows all branches.
`Action::Tool` emitted by a workflow remains read-only. Returned `Receipt` values may contain the following fields:

```json
{
  "role": "auditor",
  "tool": "lookup_stock",
  "ok": true,
  "answer": "Stock checked",
  "observation": null,
  "artifact": {"kind":"json","value":{"available":17}}
}
```

| Case | How to handle |
| --- | --- |
| Success with JSON | Check `role`, `tool`, `ok`, and business schema before using `artifact.as_json()`. JSON `null` is distinct from a missing artifact. |
| Text only | No artifact is present. Text is never automatically parsed even if it looks like JSON. |
| Failure | `ok = false` with no artifact. Cancellation or timeout may also terminate the current cycle directly. |
| Limit exceeded | `{"kind":"too_large"}`. Narrow the query rather than parsing truncated text to recover data. |

Size is measured on compact JSON encoding including quotes and escapes, capped at 16 KiB per value and 32 levels of container nesting.
Text is independently truncated to 16 KiB on UTF-8 boundaries. The entire decision event remains capped at 512 KiB, and state is capped at 64 KiB.
JSON does not confer evidence attestation, path permissions, or cross-process resource handles. Media delivers only the explicit structured payload and display text.
Workflows cannot use this mechanism to bypass page receipt verification. Interactive invocations return only the current report, while schedules persist state under existing commit rules.

Legacy ABI 2/3 events omit `artifact`. When compiling older Rust tests, code that explicitly constructs `Receipt` must add `artifact: None` or use `..Receipt::default()`. Built-in `pipeline` and `parallel` strategies remain on ABI 2.
Choices in ABI 3/4 return only the operator's answer; no choice grants write permissions. Background execution does not wait by default.
To keep questions alive across restarts, configure [durable waits](durable-workflows.md).

When implementing a host, use `SpawnTemplate::supports_schedule()` to check static role eligibility.
`SpawnRuntime::run_scheduled_tool` now returns `Result<ToolPayload, String>`.
The former `ScheduledToolOutcome.output` maps to `text` on success, while tool failures return `Err`.
Both interactive and background execution use `Event::push_tool_result` to build receipts so version and limit rules are not duplicated.

## Host owners

Install the example in an isolated test environment. Select the composite package revision by `extensions[].digest` from `plugin list --json`, and activate `tools/stock-reader`, `agents/storekeeper`, `agents/auditor`, and `workflows/stock-audit` in dependency order. Review and approve the native tool and Agents. Match revision and member via `entries[].origin` to retrieve each runtime `id`. Obtain the workflow digest from `bundles[].digest`.

Replace the placeholders below with the actual installed identifiers. Merge into your existing configuration while keeping other grants intact.

```toml
[collaboration]
spawn = ["<auditor-id>"]
delegated_tools = ["<auditor-id>/<stock-reader-id>/lookup_stock"]
workflows = ["<workflow-digest>"]
```

Workflow code uses package-local names. Grants and schedules use host-assigned runtime IDs. Adding a role to `collaboration.spawn` alone does not grant custom tools. Open a parent session with `storekeeper`'s runtime ID and verify `run_workflow` grants and tool availability. Create schedules separately, binding the parent session and workflow digest.
Static dependencies can be checked on a saved parent session; open the parent session to recheck live tools, models, and parent grants.

To revoke access, remove the matching `delegated_tools` entry. During configuration refresh, disk, runtime, and loaded sessions may briefly disagree. Refresh in Desktop's workflow inspector or via `nuo action --inspect PLAN`.
`pending` indicates synchronization is still in progress; `missing` indicates no active grant was found. Once active, queued calls and subsequent calls from running subtasks are rechecked. Calls already inside a native plugin are not forcibly interrupted, and previously returned data is not retracted. Regular subtasks use the Agent revision already loaded in the session. Workflow dispatch additionally rechecks the Agent package and workflow revision. On upgrade or rollback, re-verify revisions, bindings, and grants.
If an older host does not support the new manifest, revoke grants first and switch back to the original workflow and Agent revisions.
