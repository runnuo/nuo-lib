# nuo-host

Host execution environment and platform abstraction layer for Nuo: paths, process supervision, IPC, locks, secure files, clipboard/opener, and document extraction. Capability tool implementations live in independent `extensions/nuo-ext-*/` repositories; this crate provides the orchestration primitives they and the runtime share.

## Modules

- `paths` — Linux XDG / macOS / Windows directory resolution and project-root helpers.
- `ipc` — Unix socket / Windows named-pipe endpoints and async probes.
- `process` — process identity and supervised termination primitives.
- `supervised` — per-platform containment (Unix process groups, Windows Job Objects).
- `lock` / `secure_file` / `fsutil` — advisory locks and atomic/secure file operations.
- `workspace_sandbox` / `fs_watcher` / `fs` — confinement and filesystem helpers.
- `image` / `document` — bounded image normalization and PDF text extraction seams.
- `clipboard` / `opener` / `shell` — terminal/user integration helpers.
- `diagnostics` / `environment` — host diagnostics and environment introspection.
