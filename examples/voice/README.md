# Test Real-Time Voice with One Second of Synthetic Audio

[Studio Voice](provider.toml) declares a bidirectional voice model named `echo-1`. The [demo service](demo_service.py) receives audio only on loopback, echoes each frame back verbatim, and waits for the client to finish writing before granting credit for the next frame. It never touches microphones, speakers, commercial models, or speech recognition.

## Start the loopback service

The commands below target Linux and run from the `nuo-lib` directory. Use Wire 54 builds of `nuo` and `nuo-server` from the same build, with both on `PATH`. In the first terminal, launch the demo service inside a temporary Python 3.11+ virtual environment (not needed if you only run plugin acceptance):

```sh
demo=$(mktemp -d)
python3 -m venv "$demo/env"
"$demo/env/bin/python" -m pip install 'websockets>=14,<17'
"$demo/env/bin/python" -B examples/voice/demo_service.py --port 8912
```

## Install and authorize

Create an isolated instance in the second terminal, confirming no other `NUO_*_DIR` overrides are set. The grant file lives in the server config directory alongside `server.toml`. The commands below edit only the staged copy; packages carry no grants. In real deployments, merge entries into your existing grant file:

```sh
export NUO_HOME="$(mktemp -d)"
pkg="$NUO_HOME/studio-voice"
python3 -B examples/voice/stage.py "$pkg"
sed 's|https://studio.example/v1|http://127.0.0.1:8912/v1|' \
  examples/voice/provider.toml > "$pkg/provider.toml"
mkdir -p "$NUO_HOME/nuo-server/config"
cat > "$NUO_HOME/nuo-server/config/voice.toml" <<'TOML'
[[grants]]
provider = "studio-voice"
endpoint = "http://127.0.0.1:8912/v1"
TOML
nuo-server run --zero-tcp &
server_pid=$!
```

Once `nuo status --check` succeeds, install the plugin in the same terminal and use the Python standard library to generate 50 frames of a 440 Hz test tone. Every `nuo voice` invocation requires an explicit `--consent`; pass it only after verifying the provider and capture scope:

```sh
nuo-server plugin install "$pkg"
input="$NUO_HOME/tone.pcm"
reply="$NUO_HOME/reply.pcm"
python3 -B examples/voice/demo_service.py --tone "$input"
nuo voice studio-voice --consent --input "$input" --output "$reply"
cmp "$input" "$reply"
```

When complete, both files are 32,000 bytes and `cmp` exits zero. The output path must be a new file. To test 24 kHz, pass `--rate 24000` to both tone generation and `nuo voice` using two new filenames. Input must be mono signed 16-bit little-endian PCM with no WAV header; each 20 ms frame is 640 bytes at 16 kHz or 960 bytes at 24 kHz.

## Interruption, cancellation, and recovery

The command below plays back only the first three frames; the output must match the first 1,920 bytes of the input audio:

```sh
nuo voice studio-voice --consent --interrupt-after 3 \
  --input "$input" --output "$NUO_HOME/short.pcm"
head -c 1920 "$input" | cmp - "$NUO_HOME/short.pcm"
```

- Press Ctrl+C to cancel. Reaching EOF on input drains remaining playback, whereas interruption or cancellation closes the audio streams immediately. Samples already handed to external devices or written to files remain intact.
- On Unix, raw PCM can be piped in and out. The client opens audio streams only after receiving format confirmation. Any upstream capture program you launch yourself may begin recording earlier, so obtain consent before starting it; the caller is responsible for stopping external capture or playback programs outside the pipe.
- Delete this instance's `voice.toml` to test revocation. The daemon rechecks grants and the installed plugin revision before forwarding frames and periodically during an active session, closing both sides upon revocation. Starting a new session requires re-authorization, fresh consent, and format negotiation; undelivered audio from the prior session is never replayed.
- Stop the service in the first terminal or terminate the daemon to test disconnection. Restart both services and run again with a new output path. When finished, press Ctrl+C in the first terminal and run `kill -TERM "$server_pid"` in the second terminal to stop this instance.

See [CLI options](../../../nuo-cli-local/docs/reference/commands.md#streaming-voice), [Wire 54 integration](../../docs/reference/wire-54.md), and [provider messages and limits](../../../nuo-server-local/docs/how-to/provider-plugins.md#streaming-voice).

## Re-run standalone plugin acceptance

The command below uses a real daemon and an in-test loopback service. It requires sibling checkouts of `nuo-server-local`, `nuo-agent`, and `nuo-cli-local`, and does not require the Python demo service above:

```sh
python3 -B -m conformance --suite protocol --suite server --suite cli --require voice=L3
```
