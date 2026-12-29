# Project Notebook

`project-notes` provides only a [notebook role](agents/notebook/agent.toml), with no extra tools to compile or install.
Server stores each turn's Q&A scoped by runtime role ID and bound project root, extracting preferences from explicit self-statements.
New sessions in the same project can pass the profile and relevant prior snippets—each tagged with `context:<record ID>`—to the model.
Use synthetic data in an isolated test instance. Switching project directories or switching to a role ID from another revision uses separate memory.

## Install and try

Run from the `nuo-lib` root directory. Prepare a local Server with a configured model, `nuo`, and `jq`,
making sure both CLI tools connect to the same instance. Check the manifests and permissions first to verify that only a confined role is declared:

```sh
EXT="$PWD/examples/long-memory"
nuo-server plugin check "$EXT"
```

Put the `digest` from the check output into `REV`, then install and activate that revision. Look up the runtime ID by its origin fields:

```sh
REV='<digest from plugin check>'
nuo-server plugin install "$EXT"
nuo-server plugin activate "$REV" agents notebook
ROLE=$(nuo-server plugin list --json | jq -er --arg rev "$REV" '
  .entries[] | select(.origin.extension == "project-notes" and
    .origin.revision == $rev and .origin.member == "notebook") | .id')
nuo-server plugin reload agent
```

Each of the three calls below starts a fresh session and may incur model charges. The second call should recall `RIVER862`;
the third switches to project B, where the host must not supply preferences or citations from project A:

```sh
ROOT=$(mktemp -d)
mkdir "$ROOT/a" "$ROOT/b"
nuo --headless --project "$ROOT/a" --role "$ROLE" -p 'I prefer cobalt RIVER862' --json
nuo --headless --project "$ROOT/a" --role "$ROLE" -p 'Which cobalt color do I prefer?' --json
nuo --headless --project "$ROOT/b" --role "$ROLE" -p 'Which cobalt color do I prefer?' --json
```

## Inspect and delete

Put the `session_id` from project A's `session_init` event into `SESSION`. The local owner can export
this project's memory; the host resolves the project from the session and verifies the role ID:

```sh
SESSION='<session ID from project A>'
nuo data request - <<EOF
{"kind":"memory","request":{"action":"export","session":"$SESSION","role":"$ROLE"}}
EOF
```

Match `profile[].source_id` against `exchanges[].id` and the original text. Only after confirming you want to delete that record
and its derived profile entries, assign its ID to `SOURCE` and run:

```sh
SOURCE='<record ID to delete>'
nuo data request - <<EOF
{"kind":"memory","request":{"action":"delete","session":"$SESSION","role":"$ROLE","id":"$SOURCE","confirm":true}}
EOF
```

Export again to verify the result. `clear` erases all memory for that role in this project, and `retain` sets a retention limit
in `seconds` (1 to 31536000); both require `confirm: true`. Extending the retention window never revives expired records.
Deleting memory does not erase session transcripts, backups, or content already sent to a model.

## Cross-process verification

Run from the `nuo-lib` root directory on Unix with sibling development repositories, Python 3.11+, and `cargo-nextest`.
The staging script copies only the two manifests. The test installs that copy into a temporary instance, checks the markers and source IDs actually sent to the loopback model,
and verifies restarts, cross-project isolation, role checks, export, deletion, expiration, and clear:

```sh
export NUO_TEST_LONG_MEMORY_EXT="$(mktemp -d)/project-notes"
python3 -B examples/long-memory/stage.py "$NUO_TEST_LONG_MEMORY_EXT"
(cd ../nuo-server-local && cargo nextest run --locked -p nuo-server --test e2e \
  --profile e2e --run-ignored all --no-tests fail \
  -E 'test(=data_plugins::memory::installed_notebook_keeps_project_memory_isolated)')
```
