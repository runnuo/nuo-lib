# Nuo Contract Conformance Tests

Any host implementation can read the UTF-8 JSON files under [vectors](vectors/) and execute the same inputs with its own code.
This test crate only loads and validates the test cases. The shared protocol and both SDKs are dev-dependencies.
Run the Rust reference implementation from the `nuo-lib` root directory:

```sh
cargo nextest run --locked -p nuo-conformance --test integration
```

## Integrating other hosts

Each filename matches its `suite` name with a `.json` extension. The current `version` is 1.
`cases` is a non-empty array. Every case has a unique `id` within its suite, and reports retain both `suite` and `id`.
Pass only `input` to each invocation, then compare the output against `expected`. JSON comparison is by value: object key order does not matter,
while array order is significant. Omitted fields and explicit `null` values are distinct.

| Vector suite | Execution steps and expectations |
| --- | --- |
| [delegation_authority](vectors/delegation_authority.json) | Parse and validate `manifest`, then register that Agent in an empty delegation catalog. Replace the active tool grants sequentially using each array in `updates`. Record the complete name-sorted `scopes` after each replacement. Stop on any invalid declaration or grant; `rejected` identifies the failing stage. |
| [delegated_package_permissions](vectors/delegated_package_permissions.json) | `package` indicates whether the manifest permissions are eligible for delegation; `descriptor` additionally requires resource access rules to satisfy read-only requirements. At runtime, hosts must still verify digests, grants, and actual tool behavior. |
| [code_change](vectors/code_change.json) | `call` resolves the authorized target, single file path, and write declaration from the tool descriptor and arguments, checks conflicts against every entry in `reads`, and verifies the merged effect class of the actual access declaration and tool declaration. `undo` checks whether a journal entry is eligible for rollback. Hosts must still compare disk contents before actually restoring a file. |
| [workflow_actions](vectors/workflow_actions.json) | Validate a single workflow action under the specified ABI, role set, remaining task budget, and authorized pages, and compare whether it is accepted. Actions are not executed here. |
| [form_submission](vectors/form_submission.json) | Check the request, pending form, and preview at timestamp `now`. The SDK and protocol validate fields and values; CLI and Desktop check whether confirmation is permitted and which field contents the user can see. Covers tampering, expiration, duplicate keys, and illegal actions. |
| [workflow_receipts](vectors/workflow_receipts.json) | Decode a stdio v2 `execute` response and produce an ABI-matched receipt for `auditor`'s `lookup`. Omit sampling timestamps and compare the complete receipt. |
| [review_compatibility](vectors/review_compatibility.json) | Decode and re-encode a complete setup review to check field compatibility. `abi` corresponds to the execution declaration (`null` for legacy hosts). `can_apply` requires an unapplied preview, a valid digest, satisfied prerequisites and a valid approval. A journal ID needs a live deadline. Legacy hex tokens may omit the deadline. Every fragment in `lines` must appear in the English review text. |

Rust consumers can add this crate as a dev-dependency. The example below deserializes raw inputs into the adapter's own types:

```rust
use nuo_conformance::WORKFLOW_ACTIONS;
use serde_json::Value;

fn check(validate: impl Fn(Value) -> bool) -> Result<(), String> {
    for case in WORKFLOW_ACTIONS.cases::<Value, bool>()? {
        assert_eq!(validate(case.input), case.expected, "{}", case.id);
    }
    Ok(())
}
```

The [reference adapter](tests/integration/main.rs) also tests JSON payloads at and over
16 KiB, container nesting at 32 and 33 levels, and rejection of newer fields by older ABIs.
This suite verifies declarations and data transformations. Native process invocation, grant synchronization, client interactions, and actual model performance
require separate runtime evidence.
