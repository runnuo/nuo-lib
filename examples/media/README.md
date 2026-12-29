# Submit, Cancel, and Download Asynchronous Media Jobs

[Studio Media](provider.toml) is a declarative provider plugin that routes image requests to `paint-1` and video requests to `clip-1`. The local owner separately decides whether to allow requests to that endpoint.

The [demo service](demo_service.py) hashes the prompt to generate a 160 × 90 solid-color swatch as either a PNG image or a one-second MP4 video. It binds only to loopback and calls no commercial models. Trying images requires Python 3; trying video also requires `ffmpeg`. The example uses no access keys—use test data only. The service retains at most 64 jobs in memory and clears them on exit.

## Try it in an isolated instance

Run from the `nuo-lib` root directory. Use matching builds of `nuo` and `nuo-server` from the same build, with both commands on `PATH`. The commands below assume no other `NUO_*_DIR` path overrides are set in the terminal. Leave the demo service running in the first terminal:

```sh
python3 -B examples/media/demo_service.py --port 8911 --delay 3
```

Create an isolated instance in the second terminal, modifying only the endpoint in the temporary copy. `media.toml` lives in the instance config directory alongside `server.toml`. In real deployments, merge grant entries into your existing file and verify the target before committing:

```sh
export NUO_HOME="$(mktemp -d)"
pkg="$NUO_HOME/studio-media"
python3 -B examples/media/stage.py "$pkg"
sed 's|https://studio.example/v1|http://127.0.0.1:8911/v1|' \
  examples/media/provider.toml > "$pkg/provider.toml"
mkdir -p "$NUO_HOME/nuo-server/config"
cat > "$NUO_HOME/nuo-server/config/media.toml" <<'TOML'
[[grants]]
provider = "studio-media"
endpoint = "http://127.0.0.1:8911/v1"
TOML
nuo-server run --zero-tcp &
server_pid=$!
```

Once `nuo status --check` succeeds, run the commands below in the second terminal. Each new job needs its own UUIDv4. Save the job ID first so that even if a submit reply is lost, you can retry with the original ID and identical arguments:

```sh
nuo-server plugin install "$pkg"
image_id=$(python3 -c 'import uuid; print(uuid.uuid4())')
video_id=$(python3 -c 'import uuid; print(uuid.uuid4())')
nuo data media submit studio-media image "$image_id" 'lake color swatch'
nuo data media submit studio-media video "$video_id" 'sunset color swatch'
nuo data media status "$image_id"
nuo data media status "$video_id"
```

Once a job transitions from `pending` to `ready`, download its output. The destination must be a new file inside an existing directory on a filesystem that supports hard links. The CLI verifies offsets, artifact references, and total length page by page, publishing the file atomically only after SHA-256 verification passes:

```sh
nuo data media download "$image_id" "$NUO_HOME/preview.png"
nuo data media download "$video_id" "$NUO_HOME/preview.mp4"
nuo data media revoke "$image_id"
nuo data media status "$image_id"
```

After revocation, the status becomes `revoked` and the job can no longer be downloaded. Files already written to disk remain intact. The generic `nuo data artifacts` and `nuo data download` commands neither list nor deliver these private artifacts.

## Verify cancellation and recovery

```sh
cancel_id=$(python3 -c 'import uuid; print(uuid.uuid4())')
nuo data media submit studio-media image "$cancel_id" 'cancellation test'
nuo data media cancel "$cancel_id"
nuo data media status "$cancel_id"
```

`cancelled` means local delivery has stopped. `cancel_confirmed` is `true` if the job was cancelled before dispatch or the upstream confirmed cancellation or job absence, `null` while awaiting confirmation, and `false` if confirmation failed. HTTP 202 indicates only acceptance; the host retries within 60 seconds of the initial cancel request. Cancelling a completed job revokes local access, whereas `revoke` only revokes local access without cancelling the upstream job. Neither guarantees a refund.

To verify recovery, restart the first terminal with `--delay 20` and submit a new job. Keep the demo service running and restart the daemon in the second terminal:

```sh
kill -TERM "$server_pid"
wait "$server_pid"
nuo-server run --zero-tcp &
server_pid=$!
```

The daemon resumes polling already-submitted IDs without resubmitting them. If the process stops after recording dispatch intent but before sending the request, the upstream service may not know about the job—check upstream before retrying to avoid duplicate billing. When finished, stop the daemon in the second terminal with `kill -TERM "$server_pid"` and press Ctrl+C in the first terminal to stop the demo service.

## Permissions and limits

- Only local owner IPC can manage media jobs. The server checks the installed plugin digest, explicitly declared model, and owner-authorized API root endpoint, and never follows redirects. Once a plugin change or missing grant is detected, the job can no longer be delivered. Use `revoke` for permanent revocation so an offline remove-and-restore cycle on the grant file cannot silently re-expose a job.
- Each prompt is limited to 8,192 UTF-8 bytes. Command-line arguments may appear in shell history or process listings; for sensitive prompts, see [submitting from stdin](../../../nuo-cli-local/docs/reference/commands.md#generating-images-and-videos). While queued, prompts are kept in a private local directory; before dispatch, the server removes plaintext from the job record and keeps only a fingerprint for deduplication.
- Up to 64 active jobs are allowed. Queued/running jobs expire after 24 hours, and published artifacts are retained for an additional 24 hours. Each artifact is capped at 16 MiB. Expired jobs transition to `expired`. Upstream rejections, malformed responses, or corrupted files transition to `failed`. Job IDs are retained and cannot be reused with different arguments.
- The [provider interface](../../../nuo-server-local/docs/how-to/provider-plugins.md#asynchronous-image-and-video-jobs) supports only anonymous HTTP services targeting HTTPS or loopback IP HTTP endpoints. The server validates media containers, while actual playback compatibility must be verified separately.

## Run standalone installation tests

Requires sibling `nuo-cli-local`, `nuo-agent`, and `nuo-server-local` workspaces. The tests below use an isolated loopback service with fixed image and video fixtures and do not require running the demo service above or installing FFmpeg:

```sh
export NUO_TEST_MEDIA_EXT="$(mktemp -d)/studio-media"
python3 -B examples/media/stage.py "$NUO_TEST_MEDIA_EXT"
(
  cd ../nuo-server-local
  cargo nextest run --locked -p nuo-server --test e2e --profile e2e \
    --run-ignored only --no-tests fail --no-fail-fast -E 'test(/^media::/)'
)
```
