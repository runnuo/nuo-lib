# Reference desk · Local document retrieval

The [researcher](agents/researcher/agent.toml) combines three independent sources. For each eligible user turn, the server searches them concurrently with a shared 1,500 ms deadline. It merges up to six passages in 1,536 estimated tokens, taking one result from each source in declaration order before returning to the first.

| Source in the role | Evidence for `refund` or `退款` |
| --- | --- |
| [handbook/search_handbook](../../crates/nuo-tool-sdk/examples/handbook_search/sections.rs) | `handbook/v1#refund` describes the order ID and receipt check. The reader ranks three built-in bilingual sections using the [shared lexical search](../../crates/nuo-protocol/src/knowledge/retrieval.rs). |
| [policy-glossary/lookup_policy_term](../../crates/nuo-tool-sdk/examples/policy_glossary.rs) | `glossary/v1#refund` defines the term. Staging reuses the [glossary package](../rag/tools/policy-glossary/tool.toml). |
| [knowledge:manual](../../docs/reference/host-data.md) | A readable document can supply a local rule with its ID, revision, passage number and source. A fresh instance has no such documents. |

If one reader misses the deadline, fails, or returns a malformed batch, the host can still include the other readers' completed citations. The [local reader contract](../../docs/adr/0029-local-retrieval-contract.md) requires an attributed result for every passage in a batch. The host adds the installed source ID. Its budget may still shorten an excerpt, marked by `truncated`, or omit it. Check the original sources before relying on a model's answer.

## Install in an isolated test instance

Use the `nuo-lib` root and a new directory. You need Python 3.11+, Rust, `jq`, a running local Server with a configured model, and the CLI connected to the same instance. Model requests can incur charges. Use synthetic questions and documents.

```sh
EXT="$(mktemp -d)/reference-desk"
python3 -B examples/local-search/stage.py "$EXT"
nuo-server plugin check "$EXT"
```

Review the manifests and both binaries before approving them. Each approved native reader receives the current visible question even without manual access. Both run under the host account. The `confined` declaration provides no OS sandbox. The model can receive authorized evidence, and earlier answers and diagnostics may retain it.

Set `REV` to the reviewed `digest` from the check output. Activate both tool packages before the agent. The extension's logical member names resolve to revision-specific runtime IDs.

```sh
nuo-server plugin install "$EXT"
nuo-server plugin activate "$REV" tools handbook
nuo-server plugin activate "$REV" tools policy-glossary
nuo-server plugin activate "$REV" agents researcher
member_id() {
  nuo-server plugin list --json | jq -er --arg rev "$REV" --arg member "$1" '
    .entries[] | select(.origin.extension == "reference-desk" and
      .origin.revision == $rev and .origin.member == $member) | .id'
}
ROLE=$(member_id researcher)
HANDBOOK=$(member_id handbook)
GLOSSARY=$(member_id policy-glossary)
nuo-server plugin approve tool "$HANDBOOK"
nuo-server plugin approve tool "$GLOSSARY"
```

## Check partial results

Restart the test server and use a fresh session for each question. The first and last model requests should contain both public citations. The middle request should retain the handbook citation alone. Revocation changes future reads. It cannot remove content already sent.

```sh
ask_refund() {
  nuo --headless --role "$ROLE" -p '退款' --json
}
ask_refund
nuo-server plugin revoke tool "$GLOSSARY"
ask_refund
nuo-server plugin approve tool "$GLOSSARY"
ask_refund
```

To add a private entry, follow the [manual grant example](../rag/README.md#verify-citations-and-revocation) with the installed researcher's `ROLE`. Check the reader list whenever changing revisions.

## Verify automatically

The [SDK tests](../../crates/nuo-tool-sdk/tests/handbook_search.rs) exercise the shipped handbook directly. Run the process tests on Unix with sibling development checkouts, `cargo-nextest`, and `python3` on the path. They use an isolated instance and inspect actual requests to a loopback model. Tests inject reader faults only in private package copies.

```sh
cargo test --locked -p nuo-tool-sdk --test handbook_search
export NUO_TEST_LOCAL_SEARCH_EXT="$EXT"
(cd ../nuo-server-local && cargo nextest run --locked -p nuo-server --test e2e \
  --profile e2e --run-ignored only --no-tests fail \
  -E 'test(/^data_plugins::local_search::/)')
```
