# Coding Assistant Example: Edit, Test, and Roll Back

`checked-coding` provides a project-bound [coder role](agents/coder/agent.toml) and the [wat-editor tool package](tools/wat-editor/tool.toml). The sample file [math.wat](math.wat) mistakenly implements `add` using subtraction. The model can read the source, submit a single exact replacement, and see automated test results. Tests run WebAssembly in-process; the plugin has no shell, network, or arbitrary command entry point.

## Local automated verification

Run from the `nuo-lib` root directory. Requires the repository-specified Rust toolchain and Python 3.11+. The first command tests the editor and interpreter on their own. The remaining commands verify the full plugin on Unix with sibling development repositories, `cargo-nextest`, a real Server and CLI, and a deterministic loopback model—no external model keys required:

```sh
cargo test --locked -p nuo-tool-sdk --test checked_edit
work=$(mktemp -d)
export NUO_TEST_CODING_EXT="$work/checked-coding"
python3 -B examples/coding/stage.py "$NUO_TEST_CODING_EXT"
(cd ../nuo-server-local && cargo nextest run --locked -p nuo-server --test e2e \
  --profile e2e --run-ignored only --no-tests fail \
  -E 'test(=coding::installed_coder_tests_rolls_back_and_respects_workspace)')
```

The staging script writes only to a new directory. The process test creates a temporary `NUO_HOME` and project, granting both tools access only to `math.wat` by filename. In the test, the same plugin first submits a failing multiplication edit, then fixes addition, and finally attempts cross-project reads and writes. The test also reconnects to the session and exercises `/diff` and `/undo`.

## Manual walkthrough

Stage the package using the command above. Use a local test instance configured with a tool-calling model and have `nuo-server`, `nuo`, and `jq` ready. Inspect the [tool source](../../crates/nuo-tool-sdk/examples/checked_edit/main.rs), build artifacts, and permissions first. Native tools run under the host account, so test in an isolated environment. Source code is sent to the model, and external models may incur charges.

```sh
nuo-server plugin check "$NUO_TEST_CODING_EXT"
```

Assign the returned `digest` to `REV`. Activate the tool first, then the role, and look up their runtime IDs by extension, revision, and member name. Approve the native tool once verified:

```sh
nuo-server plugin install "$NUO_TEST_CODING_EXT"
nuo-server plugin activate "$REV" tools wat-editor
nuo-server plugin activate "$REV" agents coder
member_id() {
  nuo-server plugin list --json | jq -er --arg rev "$REV" --arg member "$1" '
    .entries[] | select(.origin.extension == "checked-coding" and
      .origin.revision == $rev and .origin.member == $member) | .id'
}
TOOL=$(member_id wat-editor)
ROLE=$(member_id coder)
nuo-server plugin approve tool "$TOOL"
mkdir "$work/project"
cp "$NUO_TEST_CODING_EXT/math.wat" "$work/project/math.wat"
nuo --interactive --project "$work/project" --role "$ROLE"
```

Confirm file operations in this project as prompted during the interactive session. Try these steps in order:

1. Enter: `Read math.wat, try replacing only i32.sub with i32.mul, report the test result, and stop.` The first assertion `add(2, 3)` produces 6 instead of 5. The tool should report `rolled_back` and restore the original file, and `/diff` should show no pending undoable changes.
2. Enter: `Read math.wat again, change i32.sub to i32.add, and verify.` The tool should report `applied` along with the updated SHA-256. Inspect the change with `/diff`.
3. Enter `/undo` to revert the successful edit. If the file was modified by another editor before running `/undo`, the host should refuse to overwrite the newer changes.

## Tool contract and boundaries

- `read_wat` takes `{"path":"math.wat"}` and returns `source` and `sha256`. It accepts only an existing regular UTF-8 file in the workspace root whose filename contains ASCII letters, digits, dots, underscores, or hyphens and does not start with a dot. Absolute paths, subdirectories, symlinks, and files larger than 16 KiB are rejected; hard links are also rejected on Unix.
- `checked_edit` takes the same `path`, the verbatim `expected_sha256`, a non-empty uniquely matching `old` string, and a different `new` string. If the file changed on disk, re-read and inspect the diff instead of retrying blindly. See [change.rs](../../crates/nuo-tool-sdk/examples/checked_edit/change.rs).
- The [verifier](../../crates/nuo-tool-sdk/examples/checked_edit/verify.rs) compiles the module from the written source and runs 8 `add(i32, i32) -> i32` test cases covering positive numbers, negative numbers, zero, and integer wraparound. It rejects imports, start functions, tables, and linear memory, and bounds call depth, stack size, and instruction count. Syntax errors, runtime traps, exhausted budgets, or assertion failures all trigger the rollback check.
- The tool stages a temporary file in the same directory and replaces the target atomically. Before rolling back, it compares the current file against the bytes it wrote and stops with a conflict report if they differ. Because comparison and rename are two separate operations, an external write occurring between them cannot be ruled out, and process termination between write and rollback can leave an unverified edit on disk. Inspect the file and journal whenever a conflict, interruption, or unconfirmed record occurs.
- This verification covers only the single file and fixed test suite defined in this example. Host path authorization, OS-level process isolation, arbitrary project builds/tests, and real-model fix quality must be evaluated separately.
