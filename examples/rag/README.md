# Joint Retrieval Over a Public Glossary and Private Manual

`policy-desk` includes the [librarian role](agents/librarian/agent.toml) and a native tool built with the [Tool SDK](../../crates/nuo-tool-sdk/examples/policy_glossary.rs). Before each turn of inference, the role gathers evidence from two sources, merging at most 4 items within a 1536-token budget and a 5-second deadline:

- `knowledge:manual` searches host-managed documents according to the active role's and session's read grants.
- `policy-glossary/lookup_policy_term` matches English and Chinese keywords for refunds and chargebacks against a fixed offline glossary. The host resolves the tool package's runtime ID when activating the role. The tool declares `retrieval.local.v1` and `speculative_safe` over stdio v2 and returns an array of cited passages.

Automatic retrieval sends the current turn's visible question to the activated glossary tool even when no manual is authorized. The tool never needs access to the manual, owner APIs, or model keys. Native binaries run under the host account, and `confined = true` does not provide OS-level isolation. Audit the source and build artifacts in an isolated test instance using synthetic data.

## Install

Run from the `nuo-lib` root directory. Requires Python 3.11+, Rust, `jq`, a local Server with a configured model, and the CLI, both talking to the same test instance. The script compiles the native binary for the current platform and requires a target directory that does not already exist:

```sh
EXT="$(mktemp -d)/policy-desk"
python3 -B examples/rag/stage.py "$EXT"
nuo-server plugin check "$EXT"
```

Verify the manifests, permissions, and `digest` from the check output, then assign the digest to `REV`. Activate the tool before activating the role that depends on it:

```sh
nuo-server plugin install "$EXT"
nuo-server plugin activate "$REV" tools policy-glossary
nuo-server plugin activate "$REV" agents librarian
member_id() {
  nuo-server plugin list --json | jq -er --arg rev "$REV" --arg member "$1" '
    .entries[] | select(.origin.extension == "policy-desk" and
      .origin.revision == $rev and .origin.member == $member) | .id'
}
ROLE=$(member_id librarian)
TOOL=$(member_id policy-glossary)
nuo-server plugin approve tool "$TOOL"
```

## Verify citations and revocation

Test with fresh sessions. The commands below create or replace `manual/refund-example` in the test instance, and model calls may incur charges. First store an owner-only document, then grant read access to this revision's role, and finally revoke access:

```sh
nuo data request - <<'JSON'
{"kind":"documents","request":{"action":"put","scope":"manual","document":{"id":"refund-example","source":"policies/refund.md","text":"Refund window is 7 days, code INTERNAL-721"}}}
JSON
ask_refund() {
  nuo --headless --role "$ROLE" -p 'refund window' --json
}
ask_refund
nuo data request - <<JSON
{"kind":"documents","request":{"action":"set_readers","scope":"manual","id":"refund-example","readers":[{"role":"$ROLE"}]}}
JSON
ask_refund
nuo data request - <<'JSON'
{"kind":"documents","request":{"action":"set_readers","scope":"manual","id":"refund-example","readers":[]}}
JSON
ask_refund
```

All three requests should include the public definition from `glossary/v1#refund`. Only the middle request should include `INTERNAL-721` and `knowledge refund-example@<revision-digest>#1 · policies/refund.md`. Revocation affects only new retrievals; prior replies and previously sent content may persist. Role runtime IDs change with each revision, so re-verify reader lists on upgrade.

## Automated verification

On Unix with sibling development repositories and `cargo-nextest`, run the test below using `EXT` from the staging step. The test creates an isolated instance, installs the plugin, restarts the server, and inspects the sources, grants, and deletions observed in requests sent to a loopback model—no external model required:

```sh
export NUO_TEST_RAG_EXT="$EXT"
(cd ../nuo-server-local && cargo nextest run --locked -p nuo-server --test e2e \
  --profile e2e --run-ignored all --no-tests fail \
  -E 'test(=data_plugins::rag::installed_librarian_combines_glossary_and_authorized_manual)')
```
