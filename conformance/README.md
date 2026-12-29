# AI Scenario Acceptance

Use the [scenario catalog](catalog.json) to define a reproducibly verifiable scope of support. Each scenario specifies concrete acceptance criteria, required capabilities, and standalone plugin test cases.
When communicating support externally, state the scenario, version, platform, level, and what has not yet been verified. An open-ended claim like "all AI scenarios" has no fixed acceptance boundary.

## Starting from shared contracts

Run from the `nuo-lib` root directory. Requires Git, Python 3.11 or later, the repository-specified Rust toolchain, and
`cargo-nextest` (locally verified with 0.9.143). The Python tooling uses only the standard library.

```sh
python3 -B -m unittest discover -s conformance
python3 -B -m conformance --require workflow=L1
```

The second command runs `contracts` by default. It only needs the current repository—no model keys or other hosts are required.
The [JSON contract test cases](../crates/nuo-conformance/README.md) can be handed directly to adapters written in other languages.
The Rust test crate is for development only; production plugins and hosts do not need to depend on the test runner.

## Verified workspace combination

Run from `runnuo/workspace/nuo-lib/` after setting up the required sibling
checkouts. The suite names below identify repositories. For `nuo-server`,
`nuo-cli` and `nuo-desktop` the runner first looks for a sibling named
`<repository>-local`. If absent, it uses the unsuffixed sibling for that
repository, as in a flat CI checkout. `nuo-agent` keeps its repository name.
The runner resolves `NUO_CLI_ROOT` the same way as the CLI suite.

Each checkout supplies its own Cargo configuration and lockfile. Inspect
`git worktree list` and run `python3 scripts/dev.py doctor` in each host
before a cross-project run. To test a release combination, use an isolated
set of aligned checkouts with committed lockfiles. Check Git revisions,
working tree state and `workspaces.*.lock` in the JSON report.

| Suite | Required workspaces | Primary verification scope |
| --- | --- | --- |
| `contracts` | nuo-lib | Shared inputs and expected outputs for delegation, permissions, file edits and undo, actions, receipts, and workflow reviews |
| `protocol` | nuo-lib | Protocol boundaries, views, loopback HTTP model adapter, approvals, and write recovery |
| `agent` | nuo-agent | Actual dispatch, revocation, and workspace authorization |
| `server` | nuo-server, nuo-cli | Installation and upgrade, persistence, scheduling, native tools, and WASM workflows |
| `cli` | nuo-cli | Terminal review output, declarative views, voice stream capture and playback, form action approval and takeover |
| `desktop` | nuo-desktop | Desktop review state machine and headless view rendering |
| `installed` | nuo-server, nuo-cli, nuo-desktop | Install the draft workflow once and pass fresh setup, answer and report receipts to both clients |

Every suite starts from the current `nuo-lib` checkout. Each workspace's build dependencies must also be installed, including native desktop libraries.
Existing Server process tests use Unix and Bash. The full combination has been verified on Linux; other platforms should collect evidence natively on that platform.
The isolated tool tests in the Server suite require Linux x86_64, a C toolchain supporting `cc -static`, Bubblewrap, usable unprivileged user namespaces, and seccomp.

```sh
rustup target add wasm32-unknown-unknown
python3 -B -m conformance --all --require-all L3
```

`--all` selects every suite. `--require-all L3` sets the same minimum for every scenario in the current catalog, including future additions.
Use individual `--require` flags instead for a narrower check. The following command verifies both clients without installing the workflow.

```sh
python3 -B -m conformance --suite contracts --suite protocol --suite cli --suite desktop \
  --require review=L2 --require declarative-view=L2 --require answer-review=L2
```

In a temporary directory, the runner stages [Reference Desk](../examples/local-search/README.md), [Inventory Relay](../examples/events/README.md), [Release Watch](../examples/autonomy/README.md), [Order Desk](../examples/business/README.md), the [reorder workflow](../examples/workflow/README.md), [dispatch team](../examples/collaboration/README.md), [research plugin](../examples/research/README.md), [monitoring roles](../examples/monitoring/README.md), [conversation provider](../examples/conversation/README.md), [stock bundle](../examples/stock/), [human review](../examples/human-review/), [coding assistant](../examples/coding/README.md), [MCP handbook assistant](../examples/mcp/README.md), [dispatch request form](../examples/application-ui/README.md), [dual-model review](../examples/multi-model/README.md), [asynchronous media provider](../examples/media/README.md), [real-time voice provider](../examples/voice/README.md), [controlled form provider](../examples/computer-use/README.md), [isolated computation tool](../examples/marketplace/README.md), and the three data examples below, handing them to the actual host to install and execute.
Model responses are supplied by deterministic local implementations. Desktop tests do not drive a physical display. CLI and Desktop tests that depend on shared JSON
vectors are marked ignored by default; the runner explicitly selects them and injects the fixture directory. Passing ordinary single-repo tests cannot substitute for this step.

## Reading the report

Each run writes standalone `report.md` and `report.json` files under `target/conformance/`.
Use `--output DIR` to specify a directory that does not yet exist. CI uploads the report from each run. The program accepts test selections and minimum requirements
and never reads previous reports. If any selected check fails, is missing, is skipped, has corrupted results, or fails to meet a minimum requirement, the process exits with a non-zero status.
Without `--require` or `--require-all`, exit code zero means only that the selected checks passed.

| Level | Cumulative evidence required to reach this level |
| --- | --- |
| L0 | Complete contract evidence is not yet available. Partial implementations may exist. |
| L1 | Every required capability has contract checks, and all of them passed. |
| L2 | Every required capability also has runtime execution checks, and all of them passed. |
| L3 | The same run also passes the scenario's standalone plugin end-to-end test cases. |
| L4 | Reserved for production acceptance. The current runner never grants this level; requiring L4 always fails. |

In the matrix, `—` means the platform or scenario was not run. `⚠` indicates an error or failure, and the level number reflects only the contiguous tiers that passed.
When inspecting `scenarios.<id>.evidence`, `gaps` lists capability checks or plugin tests missing from the catalog,
and `unmet` lists registered checks that did not pass in this run. Every `probes` entry corresponds to a single unique test.
`vectors` lists the case IDs in each group; the entire group shares one probe result. The same check may be referenced by multiple capabilities, but cannot be double-counted across levels.
Passing checks from different machines, commits, or runs cannot be combined to claim a higher level.

### General conversation

`conversation` L1 checks model message projection. L2 checks loopback HTTP responses, real-process sessions, plugin revocation, and consistency between credentials and the installed revision. L3 requires installing the [standalone conversation provider](../examples/conversation/README.md) into a real daemon and passing five process tests.

```sh
python3 -B -m conformance --suite protocol --suite server --require conversation=L3
```

The tests pause the upstream server after the first chunk of text, verify that the CLI already displays the incremental output, and then either release the stream or send Ctrl+C. They also verify restoring multi-turn messages in original order after a restart, ensuring a new session contains no content from the previous session, rejecting both existing connections and new requests after revocation, and recovering after re-approval. Static test credentials and deterministic replies are used; no commercial model or network service is required.

### Scheduled monitoring

All 14 checks for `monitoring` live in the Server suite. L1 checks schedule clocks and team constraints. L2 additionally requires patrol recovery, evidence handling, and role admission checks to pass. Server CI and the full combination require L3.

```sh
python3 -B -m conformance --suite server --require monitoring=L3
```

All four L3 process tests install the [standalone monitoring package](../examples/monitoring/README.md) into an empty instance. They verify rechecking expired evidence on the original schedule across restarts, avoiding duplicate requests after an interrupted parallel survey, cancelling in-flight work when dispatch authorization is removed, and refusing to send evidence to a revoked reviewer. Model replies come from a loopback service; the tests never fetch URLs from the release notes.

### Deep research

The 16 checks for `research` span both the protocol and server suites. L1 checks model messages and investigation team constraints. L2 checks live requests, conflict handling, current and historical receipts, and confirms that recent records do not hide archived conclusions. Server CI and the full combination require L3.

```sh
python3 -B -m conformance --suite protocol --suite server --require research=L3
```

L3 requires six [standalone plugin](../examples/research/README.md) process tests. The investigation team examines the announcement and migration notes in parallel, while the reviewer distinguishes resolved from unresolved disagreements. The workflow uses a separate local `read_url` package to verify primary text, source attribution, and evidence timestamps—covering reuse across restarts, re-investigation after changing the question, rejecting stale quotes after a page changes, isolating conflicts, and refusing verification when receipts are missing or text is rewritten. Tests use a loopback model and synthetic articles and do not evaluate the truthfulness of external sources.

### Multi-agent collaboration

The 21 checks for `collaboration` span three suites. L1 covers delegation, permissions and investigation team contracts. L2 checks runtime enforcement, including parent permissions, queued requests, role identity, cancellation and evidence handling. Server CI and the full run require L3.

```sh
python3 -B -m conformance --suite contracts --suite agent --suite server --require collaboration=L3
```

Five L3 tests install [Dispatch Desk](../examples/collaboration/README.md) in fresh instances. They inspect what each role receives, attempt an ungranted tool call, revoke a tool after discovery, and revoke or replace the reviewer while the only child slot is occupied. The loopback model returns only the requested date. The host keeps transcripts separate but cannot prevent a model from copying private information into a prompt or reply.

### Automated workflows

The `workflow` scenario has 31 checks. Five shared contract checks cover actions, receipts and delegation. Thirteen runtime checks include ABI compatibility, revision selection and task limits. L3 adds three SDK tests of the [reorder decision function](../crates/nuo-app-sdk/examples/reorder_plan.rs) and ten process tests using the [installed workflow](../examples/workflow/README.md). Server CI requires all four suites.

```sh
python3 -B -m conformance --suite contracts --suite protocol --suite agent --suite server --require workflow=L3
```

Interactive tests check the structured inventory receipt, conditional dispatch, task cap, revocation during planning or review, and grants after installing a second revision. Scheduled tests check the stored revision, state version, actual model calls and charges against a synthetic price card. The workflow only produces a recommendation.

### Long-running autonomous tasks

The `autonomy` scenario requires four contract checks, nine runtime checks and thirteen reference checks. Five SDK tests reconstruct the [Release Watch](../examples/autonomy/README.md) decision sequence. Eight process tests use the installed workflow, local owner IPC and a loopback model. Server CI requires `autonomy=L3`.

```sh
python3 -B -m conformance --suite protocol --suite server --require autonomy=L3
```

The tests follow two questions through restarts within one attempt, compare settled charges with observed model requests, race conflicting answers and kill the daemon during the second model request. They also exercise an offline expiry, a revoked grant, a changed plan and a depleted budget. Short synthetic cycles test these transitions without making a long-duration reliability claim.

### Event-driven tasks

The `events` scenario requires one graph validation check, eleven runtime checks and fifteen reference checks. The latter comprise six SDK tests and nine process tests for [Inventory Relay](../examples/events/README.md). Server CI requires `events=L3`.

```sh
python3 -B -m conformance --suite protocol --suite server --require events=L3
```

Scheduled resume recovers a durable parent before indexing completes. The recovery checks cover deleted and unknown parents, legacy IDs and mismatched journals.

Two independently installed workflows exchange a change hint within one session. The tests check coalescing, per-subscriber consumption, restart after an interrupted request, key filtering and independent inbox acknowledgement. They also replace an observation before the first reply arrives and verify that neither a workflow nor a plain text subscriber publishes a stale result. Intermediate changes can be skipped when a newer eligible batch is available.

### Coding assistant

`coding` uses the [file change contract](../crates/nuo-conformance/vectors/code_change.json) to verify scope, read/write conflicts, operation classification, and undo eligibility. Runtime checks additionally verify version conflicts, real file edits and test execution, failure recovery, write-ahead journaling, and content comparison before undo. Shared-library CI requires only L1.

Server CI and the full combination require L3. The [standalone plugin](../examples/coding/README.md) reads WebAssembly text inside an authorized workspace, and the loopback model constructs a replacement from the read revision. An interpreter executes a fixed integer-addition test suite. The real host verifies rollback on test failure, undo after success, refusal to overwrite subsequent edits, and blocking cross-project reads and writes. This evidence is limited to a single file, a fixed function interface, and budgeted tests; it does not cover general project builds or arbitrary shell commands.

### MCP ecosystem

`mcp` contracts cover server configuration and role snapshots. Runtime checks verify the intersection of role and server grants, catalog change notifications, pagination and content filtering, stale handle invalidation after reconfiguration, transport fault recovery, and cancellation. Server CI and the full combination require L3.

The [handbook assistant](../examples/mcp/README.md) is verified using a separately installed role and a user-configured stdio server. The loopback model lists and reads resources and fetches text prompts in turn. The host rejects unauthorized calls, receives change notifications for both catalogs, and removes tools after revocation. Acceptance covers only the documented subset of operations and local servers. To re-run just this minimum requirement, use the command below (other tests in the selected suites will also run):

```sh
python3 -B -m conformance --suite contracts --suite protocol --suite agent --suite server \
  --require mcp=L3
```

### Application forms

`application-ui` L1 uses [22 shared test cases](../crates/nuo-conformance/vectors/form_submission.json) together with SDK and protocol tests to check fields, receipts, actions, and validity windows. L2 adds host recovery, CLI arguments and previews, headless Desktop controls, and confirmation checks. Both clients must make identical decisions for identical inputs.

The full combination requires L3. The [dispatch request plugin](../examples/application-ui/README.md) is installed on a real Server and previewed and submitted locally via CLI. Process tests cover restarts, remote rejection, field tampering, duplicate confirmation, and expiration. Evidence is limited to host-provided declarative controls and local owner actions. Single-repo CI requires only L1 when both clients and Server are not run together.

### Multi-model collaboration

`multi-model` L1 requires the host to validate owner-configured roles, private-data grants, target endpoints, and budgets, while rejecting plugin presets that try to grant model routes. L2 additionally verifies actual models, rate cards, cost upper bounds, prompt isolation, and fallback only after explicit refusals. Reloading an unchanged provider during credential binding preserves its route. Changes to its endpoint or credential source invalidate the pending route. L2 requires Protocol, Agent, and Server evidence together.

L3 requires installing the [dual-model review package](../examples/multi-model/README.md) and passing three standalone process tests covering per-step billing, allowed and disallowed 429 fallbacks, revoking a backup connection mid-run, and blocking redirects. The default connection is used only for the parent session. Pricing comes from mock providers; tests do not evaluate commercial model response quality or actual billing.

```sh
python3 -B -m conformance --suite contracts --suite protocol --suite agent --suite server \
  --require multi-model=L3
```

### Asynchronous media generation

`media` L1 checks provider declarations, owner commands, job IDs, and chunked downloads. L2 verifies persistence ordering, expiration, cancellation, grant invalidation, and file container validation on the Server. L3 also installs the [standalone provider](../examples/media/README.md) and runs three real-process tests. The tests forcibly terminate and restart the daemon, confirm that each image and video job is submitted only once, and check that late results, corrupted files, redirects, revocation, and remote connections cannot bypass delivery checks.

```sh
python3 -B -m conformance --suite protocol --suite server --require media=L3
```

The tests use a local loopback service and fixed PNG and MP4 files, requiring no FFmpeg. Acceptance does not cover commercial providers, real model output quality, or media playback compatibility.

### Real-time voice

`voice` L1 checks voice model declarations, explicit capture consent, audio formats, and single-frame encoding. L2 requires CLI and Server to pass independent capture and playback flow control, interruption, disconnect release, authorization, and playback drain checks in the same run. L3 also requires installing the [standalone voice provider](../examples/voice/README.md) and passing five process tests: negotiation and bidirectional streaming, permissions and revocation, malformed frames and credit overdraw, interruption and cancellation, and fresh consent after disconnect.

```sh
python3 -B -m conformance --suite protocol --suite server --suite cli --require voice=L3
```

The tests use synthetic PCM, local IPC, and a loopback WebSocket. They do not access audio hardware or require the Python demo dependencies. Real microphones, speakers, audio drivers, model quality, and end-to-end latency require separate verification.

### Controlled computer use

`computer-use` L1 checks model declarations, sharing consent, control scopes, click coordinates, and command formats. L2 requires CLI and Server to pass visible-field filtering, per-action approval, timeouts, manual takeover, and disconnect handling in the same run. L3 also requires installing the [standalone provider](../examples/computer-use/README.md) and passing five process tests: normal edits, owner authorization and revocation, out-of-scope and stale rejections, manual takeover, and disconnect and ticket replay protection.

```sh
python3 -B -m conformance --suite protocol --suite server --suite cli --require computer-use=L3
```

The acceptance target is an in-memory terminal form. The loopback service sees only controls explicitly shared with it and cannot operate the system desktop, browser, or input devices. Automated acceptance uses an in-test service and does not require installing Python's `websockets` package.

### Third-party plugin marketplace

`marketplace` L1 requires manifests to bind a single executable and tool name, restrict permissions, and enforce version upgrade rules. L2 adds static executable validation, refusing to start when isolation is unavailable, replacement and authorization checks, symlink rejection, and argument/reply bounds. L3 installs the [standalone computation tool](../examples/marketplace/README.md) into a real daemon and runs four process tests verifying isolated computation and restarts, revocation, incompatible dependency preservation and re-approval on upgrade, and rejecting downgrades or expanded permissions.

```sh
python3 -B -m conformance --suite protocol --suite server --require marketplace=L3
```

This tier verifies only `isolated-stdio` on Linux x86_64. The test executable attempts to read, write, and create files, spawn processes, and open network sockets; all must be denied. Falling back to plain `stdio` when isolation fails is prohibited. Acceptance does not cover online distribution, publisher identity, or other native tools. See [server isolation rules](../../nuo-server-local/docs/how-to/isolated-tools.md).

### Local document retrieval

`local-search` requires two contract checks, twelve runtime checks and nine reference checks. Shared-library CI requires L1. The Agent suite checks session and hook disables, and Server CI requires the installed [Reference Desk](../examples/local-search/README.md) to reach L3.

```sh
python3 -B -m conformance --suite protocol --suite agent --suite server --require local-search=L3
```

Three SDK tests cover bilingual citations, ranking and input validation. Six Server process tests inspect actual model requests on a resumed thread. They check document grants, tool revocation, incomplete frames, malformed batches, explicit failures and timeouts. For each reader fault the other two sources keep their own citations and all three sources contribute again on the next healthy turn. The fault tests replace the glossary only in disposable copies of the package.

### Data scenarios

The three L2 gates for [knowledge, role memory, and file analysis](../docs/reference/host-data.md) verify the following behaviors:

- `rag` requires 100% Hit@3 and at least 80% P@1 on five fixed English questions and five fixed Chinese questions respectively, with unauthorized distractor documents invisible. Live-process tests verify grants, revocation, deletion, and citations. This small fixed set is for regression checks only.
- `long-memory` verifies cross-session recall, role and project isolation, offline export, deletion, clearing, restarts, retention policies, capacity eviction, and cache invalidation.
- `analysis` transfers 4,500,002 bytes through the CLI, checks file digests, exact sums, and model requests, and verifies per-chunk revocation, expiry cleanup, and Desktop sandbox isolation.

Each of the three scenarios requires a standalone plugin for L3. Process tests start from an instance with no preconfigured test roles, verify package digests, install and activate via Server, and approve native tools as needed. Tests look up runtime IDs from the manifest by extension, revision, and member name, restart the server, open a fresh session via CLI, and inspect the actual requests sent to the loopback model.

| Scenario | Independently installable example | Additional evidence |
| --- | --- | --- |
| `rag` | [Public glossary and private manual](../examples/rag/README.md) | The SDK tool returns public definitions with citations. The manual is visible only to authorized runtime IDs; after revocation or deletion, only the public definition remains. |
| `long-memory` | [Project notebook](../examples/long-memory/README.md) | The manifest declares project-scoped memory. Two projects remain isolated across restarts, verifying citations, profile provenance, export, deletion, expiry, and clear. |
| `analysis` | [Integer column analysis](../examples/analysis/README.md) | CLI uploads 4,370,000 bytes. The loopback model extracts the sum and row count of 460,000 rows from the authorized summary, and the SDK tool returns the reduced fraction `3/2`. Neither revocation nor deletion leaves summaries accessible. |

`contracts` and `protocol` together provide the L1 prerequisites for all three. Server CI additionally selects `agent` and `server` and requires `long-memory=L3`. The other two scenarios also depend on CLI and Desktop checks for L2 and collect full evidence via the complete combination. Without a scenario's own plugin evidence, that scenario caps at L2. Native tools run under the host account; OS-level sandboxing of malicious binaries is outside this acceptance scope.

### Workflow reviews and report display

Use the following command from `nuo-lib` to check the three client scenarios together.

```sh
rustup target add wasm32-unknown-unknown
python3 -B -m conformance --suite contracts --suite protocol --suite cli --suite desktop --suite installed \
  --require review=L3 --require answer-review=L3 --require declarative-view=L3
```

The `installed` suite installs [the draft workflow](../examples/human-review/README.md) into a fresh local server. The CLI creates a plan and answers a real wait.
The runner gives each client a private copy of the same three captures and deletes the temporary directories on exit. The results include the host check and separate client checks for each operation.

| Scenario | What both clients check |
| --- | --- |
| `review` | Show missing setup prerequisites, check the returned plan against the request and accept only a live, matching approval. An acknowledgement cannot authorize another write. |
| `answer-review` | Bind an answer to the current question, exact choice and phase. Withhold approval for a changed or closed wait. |
| `declarative-view` | Render the final report at narrow and wide sizes and show fallback text for an unknown node. Reading the report cannot submit an action. |

Each scenario needs the shared installation and both of its client checks in the same run. Without `installed` the ceiling is L2.
Desktop runs its state transitions and renderer headlessly against the captured replies. This does not exercise native input or a live Desktop connection to the workflow.

### Human review and business automation

`human-review` verifies that a real guest recovers its original task after a forced kill and restart using fixed model replies.

The `business` scenario requires six contract checks, ten runtime checks and thirteen reference checks. Shared evidence covers file writes, setup and a loopback order service that drops its reply after accepting a purchase. L3 adds three SDK tests and ten process tests of [Order Desk](../examples/business/README.md). They install the form workflow, confirm a draft over owner IPC and exercise a separate trusted owner program against a simulated SQLite target. Server CI requires `business=L3`.

```sh
python3 -B -m conformance --suite contracts --suite protocol --suite server --require business=L3
```

Tests cover stale approvals, concurrent confirmations, process termination after commit, mismatched receipts and recovery after plan removal. Integrating a real business system still requires verifying its own deduplication scope,
record retention period, and query consistency. See [durable waits and write operations](../docs/reference/durable-workflows.md).

## Adding scenarios and hosts

1. Register a stable ID, observable acceptance criteria, and required capabilities under `scenarios`. For any capability lacking evidence, fill in `gap`
   and leave the corresponding `contract` or `runtime` array empty. Leave `reference` empty when no standalone plugin test exists.
2. Place portable inputs, expected behaviors, and rejection cases in the shared library. When adding a new JSON vector file, register a Rust test with the same name,
   and verify authorization changes, version compatibility, post-failure state, and resource cleanup in actual hosts. Avoid early returns inside tests to mask missing environments.
3. Register the owning suite, full nextest binary ID, full test name, and actual assertion under `probes`. Cases are selected by exact name
   with retries disabled. Passing setup scripts do not count as scenario evidence. Re-run whenever the catalog or vectors change during execution.
4. In CI environments that have the necessary dependencies, select all prerequisite suites and lock the committed floor with `--require`. Add counterexamples for each commitment
   to verify that removing prerequisite evidence, forging actions, or adding unsupported versions causes failure.

Production acceptance additionally requires fixing an evaluation set, pre-declared quality thresholds, and cost and latency budgets for each target platform, model version, and plugin version.
Preserve repeated measurements and failure samples, and verify real permission isolation, restart recovery, idempotency, load behavior, and rollback.
At release time, list only combinations meeting these conditions; a single simulated-model test cannot measure real model quality.
