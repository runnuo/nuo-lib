# Pre-release extension verification

Only a local `nuo-server` binary is required. The example below uses the built-in sequential strategy and requires no SDK installation, running daemon, model configuration, or network access.

```sh
nuo-server plugin init nuo-ext-demo --kind extension --id demo
cd nuo-ext-demo
nuo-server plugin check .
nuo-server plugin pack . --out dist
nuo-server plugin verify . --cases cases.json --artifact dist/demo
```

Use `--kind workflow` to scaffold a standalone workflow, which delegates to the built-in `explore` agent by default. Both templates ship with a paused `example.toml` schedule and two contract cases. Review the cases whenever you change prompts or actions. Packing uses the manifest ID as the output subdirectory name; choose a fresh empty directory if the target already exists.

## Verification scope

| Command or flag | What it checks |
| --- | --- |
| `plugin check DIR` | Parses source manifests, checks declarations, assets, host version constraint, and workflow compilation, and outputs the package digest |
| `plugin verify DIR` | Temporarily packs and re-checks the package, compares both receipts, resolves internal and external dependencies, and verifies bindings |
| `--dependency DIR` | Supplied once per external tool package or Agent; the directory name must equal the manifest ID. Tools required by dependency Agents must also be supplied. Built-in Agents resolve automatically. Duplicate or unused inputs are errors |
| `--cases FILE` | Runs contract cases against the workflow in the temporary packed artifact |
| `--artifact DIR` | Compares files, directories, and raw bytes against the release directory, rejecting symlinks, missing files, and extra files. On Unix, also checks executable and special permission bits |

Dependency directories must contain built assets. Verifying native tools reads only their manifests and assets without spawning processes.
Verification never reads installed packages to fill in missing dependencies, and never writes trust or schedule state.
Omitting `--cases` skips action testing, and omitting `--artifact` skips comparing against an existing release directory.
Artifact consistency proves match against the source and assets of the current build only; it does not attest publisher identity or live service availability.

## Workflow contract cases

The JSON file is capped at 2 MiB and holds 1 to 64 independent cases with unique names. Every declared workflow must be covered at least once.
Set `workflow` to the workflow ID from the manifest. `event` and `expect` are parsed as `Event` and `Action` from the [application ABI](app-v2.md).
The host uses workflow-local Agent names and compares the full typed action field by field, including prompts, batch ordering, and committed state.
Workflow decisions run locally without dispatching actions; subsequent steps supply receipts explicitly via `event.results`.

ABI 3 and 4 can request read-only tools. Case verification shares action validation with the runtime, checking role, tool name, argument shape, and size.
Both successful tool receipts and emitted calls must satisfy Agent declarations. Custom calls also check version bindings and package permissions.
Only ABI 4 may carry a structured `artifact` in a successful receipt; see [the stock example and edge cases](delegated-tools.md).
ABI 4 `await_form` cases can pass `human_form` into the next decision; see the [dispatch application cases](../../examples/application-ui/cases.json).
Offline verification cannot confirm the descriptors actually exported by a binary, owner grants, parent session constraints, or external data source availability.

```json
[
  {
    "name": "dispatch",
    "workflow": "demo",
    "event": {
      "abi": 2, "instance": "sample", "cycle": 1, "started": 100, "now": 100,
      "objective": "Summarize.", "settings": {}, "state": null,
      "pages": [], "remaining": 1, "results": []
    },
    "expect": {"action": "run", "role": "demo", "prompt": "Summarize."}
  }
]
```

## Verifying Scout in CI

Build Scout's WASM and the Web tool package first. Run the following from the workspace root and publish the verified directory.

```sh
set -eu
src=nuo-ext-scout
out=$(mktemp -d)
nuo-server plugin pack "$src" --out "$out"
nuo-server plugin verify "$src" \
  --dependency nuo-ext-web/dist/web \
  --cases "$src/cases.json" --artifact "$out/scout" > "$out/verification.json"
```

CI determines pass/fail from the exit code. Valid invocations write JSON to stdout containing `ok`, `host`, and `errors`.
After a successful pack, `package` holds the receipt and `resolved` records resolved external dependency digests or built-in markers.
`cases` reports the number of executed cases, and `artifact` is `"matched"` when directory comparison succeeds.
Errors include a `stage` and `message`, plus optional member, workflow, or case names.
Archive the receipt alongside external packages for reproducibility. Before going live, separately verify grants, real tools, and schedule execution.
