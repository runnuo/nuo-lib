# Runnuo development workspace

Open projects directly here. Before editing or after resuming, check
`git status --short --branch` and `git worktree list` in the target repository.

- `nuo-server/`, `nuo-cli/` and `nuo-desktop/` are linked checkouts on
  `local`. Use these paths for code, documentation, tests and formatting.
- `nuo-lib/`, `nuo-agent/`, `nuo/` and the individual packages under
  `providers/`, `tools/` and `roles/` use their own single checkouts.
- `apps/` is reserved for application packages.
- The same three host names under `../runnuo-release/` are on `main`.
  Only edit those during explicitly requested integration, release or sync work.

Verify unexpected paths or branches. Preserve uncommitted work. Keep local
Netune pin adjustments and generated Cargo locks unstaged in the linked
checkouts. See README.md and nuo-lib/docs/dev/guides/worktrees.md.
