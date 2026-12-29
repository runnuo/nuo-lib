# Exact Mean of an Integer Column

`column-analysis` contains the `analyst` role and the native tool package `column-math`. The host checks authorization and verifies the file chunk by chunk; the role extracts `integer_column.sum` and `lines` from the current turn's summary and calls `exact_mean` to compute the reduced fraction. The tool performs only integer arithmetic and never reads files, queries storage, or invokes owner APIs.

## Build and install

Run from the `nuo-lib` root directory. Requires Rust, Python 3.11+, and matching `nuo-server` and `nuo` binaries for your platform. Configure a tool-calling model on your local test server first, then manage plugins and files as the local owner. Native binaries run under the host account; `confined = true` does not provide OS-level isolation. Review the [tool source](../../crates/nuo-tool-sdk/examples/column_math.rs) and build artifacts before approving.

```sh
work=$(mktemp -d)
python3 -B examples/analysis/stage.py "$work/column-analysis"
nuo-server plugin check "$work/column-analysis"
nuo-server plugin install "$work/column-analysis"
```

Set `REV` to the `digest` from the check receipt. Activate the tool first, then activate the role that depends on it:

```sh
nuo-server plugin activate "$REV" tools column-math
nuo-server plugin activate "$REV" agents analyst
nuo-server plugin list --json
```

From `entries[]`, find the entries whose `origin.revision` matches `REV`. Assign the `id` of the entries with `origin.member` equal to `column-math` and `analyst` to `TOOL_ID` and `ROLE_ID`, respectively. Use these runtime IDs for subsequent grants:

```sh
nuo-server plugin approve tool "$TOOL_ID"
printf '1\n2\n2' > "$work/numbers.txt"
nuo data upload "$work/numbers.txt" text/plain 3600
```

## Verify authorization and results

Assign the uploaded receipt's `id` to `ID`. First inspect the file as the owner to confirm that the three lines sum to `"5"`, then grant read access specifically to the role. Separate `artifact:ID` from surrounding text with whitespace in the prompt:

```sh
nuo data analyze "$ID"
printf '{"kind":"artifact","request":{"action":"grant","id":"%s","reader":{"role":"%s"}}}\n' \
  "$ID" "$ROLE_ID" | nuo data request -
nuo --headless --role "$ROLE_ID" -p "Use exact_mean to compute the mean of artifact:$ID and cite the source." --json
```

The tool should receive `{"sum":"5","count":3}`, display `Exact mean = 5/3`, and return the structured output `{"numerator":"5","denominator":3}`. The reply should cite `artifact:ID@sha256`. Verify the citation, tool arguments, and host summary—the tool only validates argument format and bounds and cannot prove that the model transcribed the summary accurately.

After revoking the grant, retry in a new session. Unless another role or session grant exists, the host no longer provides the summary and the role should report that it cannot compute the mean. Revocation does not erase content already sent to the model or prior replies:

```sh
printf '{"kind":"artifact","request":{"action":"revoke","id":"%s","reader":{"role":"%s"}}}\n' \
  "$ID" "$ROLE_ID" | nuo data request -
nuo --headless --role "$ROLE_ID" -p "Compute the mean of artifact:$ID and cite the source." --json
```

## Input limits and tests

- The [host data interface](../../docs/reference/host-data.md) limits file size to 256 MiB. Text is split on LF; the final line may omit a trailing newline. Each line must be a single signed 64-bit integer of at most 64 bytes. Empty files, blank lines, headers, multiple columns, or binary data do not produce a valid integer-column summary. The retrieval budget is 1536 tokens with a 5-second deadline.
- `sum` must be a canonical decimal integer string, and `count` must be an integer from 1 to 134217728. The tool rejects extra fields, sums outside the feasible range for the given line count, floating-point values, and leading zeros. The numerator is returned as a string to preserve precision, the denominator is always positive, and integers are formatted as `n/1`.

You can run the tool's unit tests standalone without starting a server or configuring a model:

```sh
cargo test --locked -p nuo-tool-sdk --features plugin-runtime --example column_math
```

On Unix, verify the full end-to-end flow using sibling development repositories, `cargo-nextest`, and the package staged above. The test uploads 460,000 integer lines to an isolated instance, and a loopback model calls the tool using the authorized summary in its request. The expected sum is `690000` and the expected mean is `3/2`. After revocation or deletion, no summary is returned:

```sh
export NUO_TEST_ANALYSIS_EXT="$work/column-analysis"
(cd ../nuo-server-local && cargo nextest run --locked -p nuo-server --test e2e \
  --profile e2e --run-ignored all --no-tests fail \
  -E 'test(=data_plugins::analysis::installed_analyst_computes_mean_from_authorized_summary)')
```
