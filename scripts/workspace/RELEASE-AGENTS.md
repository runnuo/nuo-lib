# Runnuo release and integration workspace

The three host directories here are primary Git checkouts on `main`.
Use them only for explicitly requested integration, promotion or release work.
For development, use the same repository name under `../runnuo/` on `local`.
Check `git worktree list` and both statuses before editing or syncing.
Preserve pending changes and keep local dependency overrides out of releases.

Use the reviewed release lock and verify it with `python3 scripts/dev.py doctor`.
Shared tooling lives in `../runnuo/nuo-lib/` relative to this workspace.
See `../runnuo/README.md` for the repository map and promotion instructions.
