# Step-by-Step Action Confirmation in an Isolated Form

The [Studio Computer](provider.toml) [demo service](demo_service.py) proposes changing the packing note to `Packed` and then checking the ready-for-review box. You can approve each step individually or take over manually at any point. Every action stays inside the in-memory [sample form](surface.json) and never touches the desktop, browser, keyboard, mouse, or clipboard. The service binds only to loopback and requires no model keys.

## Start the demo service

The steps below target Linux. Start both terminals in the `nuo-lib` directory using Wire 54 builds of `nuo` and `nuo-server` from the same build, with both on `PATH`. In the first terminal, create a temporary Python 3.11+ virtual environment and leave the service running:

```sh
demo=$(mktemp -d)
python3 -m venv "$demo/env"
"$demo/env/bin/python" -m pip install 'websockets>=14,<17'
"$demo/env/bin/python" -B examples/computer-use/demo_service.py --port 8913
```

## Prepare an isolated instance in the second terminal

Confirm that no other `NUO_*_DIR` overrides are set. The commands below modify only the staged copy of the demo plugin. Packages carry no grants; the owner approves the provider ID and exact root endpoint separately in `computer.toml` alongside `server.toml`. Never overwrite another instance's grant file:

```sh
export NUO_HOME="$(mktemp -d)"
pkg="$NUO_HOME/studio-computer"
python3 -B examples/computer-use/stage.py "$pkg"
sed 's|https://studio.example/v1|http://127.0.0.1:8913/v1|' \
  examples/computer-use/provider.toml > "$pkg/provider.toml"
mkdir -p "$NUO_HOME/nuo-server/config"
cat > "$NUO_HOME/nuo-server/config/computer.toml" <<'TOML'
[[grants]]
provider = "studio-computer"
endpoint = "http://127.0.0.1:8913/v1"
TOML
chmod 600 "$NUO_HOME/nuo-server/config/computer.toml"
nuo-server run --zero-tcp &
server_pid=$!
```

Once `nuo status --check` succeeds, install the plugin in the second terminal and inspect the sample form to see what will be shared:

```sh
nuo-server plugin install "$pkg"
cat examples/computer-use/surface.json
```

## Approve two edits

`--consent` grants permission for this session to share the form ID along with the ID, row, label, type, and value of controls listed via `--observe`. The local daemon holds the full form, while the loopback service sees only `note` and `ready`; `private` stays local. `--operate` specifies which visible controls may receive proposed edits. Remove both `--operate` flags to test read-only mode:

```sh
nuo computer studio-computer --consent \
  --surface examples/computer-use/surface.json \
  --observe note --observe ready --operate note --operate ready \
  > "$NUO_HOME/result.json"
```

1. Check `LOCAL REVIEW` in the terminal to verify form `dispatch`, row 1 control `note`, and proposed value `Packed`. If you agree, enter the full `approve` line shown in the prompt, including the complete ticket.
2. Next, verify row 3 control `ready` and click coordinates `(1, 3)`. If you agree, enter the second `approve` command. Each ticket is single-use and the server waits up to 30 seconds. Never copy commands from form text or auto-approve proposals.
3. Once the command exits cleanly, run `cat "$NUO_HOME/result.json"`. `note` should be `Packed`, `ready` should be `true`, and `private` should still be `Owner only`. The original input file is unchanged.

Prompts and the rendered surface go to stderr, and the complete final form goes to stdout—both include private fields. Keep stdin under your direct control. Shell redirection truncates the output file before the command starts, so always redirect to a new private path and never to the input file.

## Takeover, finish, and revocation

Run the `nuo computer` command again, writing output to `manual.json` instead. Approve the first action, and when the second proposal appears, enter `takeover`. Once the `Manual control` prompt appears, enter these lines one by one:

```text
text private Updated by owner
click ready
finish
```

Takeover disconnects the provider and invalidates any pending approval so only the local user can edit the form; automated control cannot resume in the same session. In the output, `private` should be `Updated by owner` and `ready` should be `true`.

- Entering `finish` directly keeps completed edits and discards any pending proposal. Ctrl+C, EOF on stdin, disconnect, or timeout cancels the session without emitting a final form. Running again requires fresh consent.
- To verify revocation, remove this temporary instance's `computer.toml` from another terminal while waiting on an approval and confirm that the session terminates. Sharing again requires re-granting authorization. Revocation cannot retract fields that were already sent.
- When finished, press Ctrl+C in the first terminal and run `kill -TERM "$server_pid"` in the second terminal to stop the demo daemon.

See [CLI options](../../../nuo-cli-local/docs/reference/commands.md#controlled-computer-use), [Wire 54 integration](../../docs/reference/wire-54.md), and [provider interface](../../../nuo-server-local/docs/how-to/provider-plugins.md#controlled-computer-use).

## Standalone plugin acceptance

The command below uses a real daemon and an in-test loopback service. It requires sibling workspaces `nuo-server-local`, `nuo-agent`, and `nuo-cli-local`, and does not require running the Python demo service above:

```sh
python3 -B -m conformance --suite protocol --suite server --suite cli --require computer-use=L3
```
