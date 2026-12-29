# Verify Multi-Turn Streaming Conversation Locally

[Studio Chat](provider.toml) is a declarative provider using the OpenAI Chat Completions protocol and statically declaring model `echo-1`. Its companion [Python loopback service](demo_service.py) is stateless. The fact that the second turn can recall the secret code demonstrates that the host sends prior turns to the provider. The service can also count down slowly so you can test interruption.

This demo requires only the Python 3.11+ standard library and matching builds of `nuo-server` and `nuo`. Start both terminals in the `nuo-lib` directory with both binaries on `PATH`. The steps below follow the Linux directory layout.

## Start the loopback service

Run this in the first terminal and keep it in the foreground once the listening address appears. The service binds only to `127.0.0.1` and accepts only the sample credential `test-key`. Send only synthetic data and never real keys. If the port is in use, pass the same alternate port to the Python commands in both terminals.

```sh
python3 -B examples/conversation/demo_service.py --port 18765
```

## Install the standalone provider

In the second terminal, confirm that no `NUO_*_DIR` directory overrides are set, then create an isolated instance. The commands below are intended only for a fresh temporary directory. The staged package contains only the provider manifest; connections and credentials are configured separately by the instance owner.

```sh
demo=$(mktemp -d)
export NUO_HOME="$demo/home"
pkg="$demo/studio-chat"
python3 -B examples/conversation/stage.py "$pkg" --port 18765
mkdir -p "$demo/project" "$NUO_HOME/nuo-server/config" "$NUO_HOME/nuo-server/state"
cd "$demo/project"
cat > "$NUO_HOME/nuo-server/state/connections.toml" <<'TOML'
[[connections]]
name = "echo-demo"
provider = "studio-chat"
TOML
printf '[connections]\necho-demo = "test-key"\n' > "$NUO_HOME/nuo-server/state/credentials.toml"
chmod 600 "$NUO_HOME/nuo-server/state/credentials.toml"
cat > "$NUO_HOME/nuo-server/config/client.toml" <<'TOML'
[connection]
default_connection = "echo-demo"
default_model = "echo-1"
TOML
nuo-server plugin check "$pkg"
nuo-server run --zero-tcp &
server_pid=$!
```

Once `nuo status --check` succeeds, install the provider in the same terminal and verify its ID, digest, and loopback endpoint:

```sh
nuo-server plugin install "$pkg"
nuo-server plugin list --json
```

## Observe conversation, restart, and cancellation

```sh
nuo --headless --json -p 'Remember code: MINT'
nuo --headless --json --resume -p 'What is the secret code?'
nuo thread ls --json
```

Both turns should report the same `session_id` in `session_init`. `provider` displays connection name `echo-demo` and `model` is `echo-1`. The second turn emits three `text_delta` events that concatenate to `Your secret code is MINT.`, matching `round_completed.response`. You may replace `MINT` with any 2 to 8 uppercase ASCII letters.

Stop and restart the daemon while keeping `NUO_HOME` and the current project directory unchanged:

```sh
kill -TERM "$server_pid"
wait "$server_pid"
nuo-server run --zero-tcp &
server_pid=$!
```

Once `nuo status --check` succeeds, list threads again. Verify the original session's `id` and `message_count`, then ask again—the provider should still return the earlier secret code:

```sh
nuo thread ls --json
nuo --headless --json --resume -p 'What is the secret code?'
```

Run the next command and press Ctrl+C once after the countdown starts. Verify the `round_interrupted` event and non-zero exit code. The cancelled reply must not emit `round_completed`:

```sh
nuo --headless --json --resume -p 'Count slowly'
```

## Revocation and recovery

After revoking the provider, try both resuming the existing session and starting a new session. Both requests should return `provider plugin revoked` and exit non-zero. Revocation cannot retract content already sent to the service and does not actively abort an in-flight reply.

```sh
nuo-server plugin revoke provider studio-chat
nuo-server plugin list --json
nuo --headless --json --resume -p 'What is the secret code?'
nuo --headless --json -p 'Hello'
```

Verify that `admission` in the plugin list is now `revoked`. Revocation applies by provider ID and persists across restarts and package replacements; uninstalling clears the revocation record. After verifying the package digest and endpoint, you can re-approve it and start a new conversation. This example's admission status returns to `not_required`. After sending the message, stop the demo daemon and press Ctrl+C in the first terminal to shut down the loopback service. Sessions and configuration remain in the temporary directory.

```sh
nuo-server plugin approve provider studio-chat
nuo-server plugin list --json
nuo --headless --json -p 'Hello'
kill -TERM "$server_pid"
wait "$server_pid"
```

## Re-run automated acceptance

Return to the `nuo-lib` root directory to run the conformance suite. Requires sibling checkouts of `nuo-agent`, `nuo-server-local`, and `nuo-cli-local` along with the [conformance toolchain requirements](../../conformance/README.md). The [process tests](../../../nuo-server-local/tests/e2e/conversation.rs) launch an isolated instance and their own loopback service, so you do not need to start the Python service manually. Acceptance covers the host conversation flow and does not evaluate commercial model quality.

```sh
python3 -B -m conformance --suite protocol --suite server --require conversation=L3
```
