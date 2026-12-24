# Runnuo development workspace

Use `runnuo/` for everyday work. Its sibling `runnuo-release/` contains
the three primary checkouts for integration and releases. Open the desired
directory directly. Run Git commands inside the individual repository.

## Repository map

| Daily development | Primary checkout | Responsibility |
| --- | --- | --- |
| `nuo-server/` | `../runnuo-release/nuo-server/` | Daemon, sessions, collaboration, scheduling and plugin hosting |
| `nuo-cli/` | `../runnuo-release/nuo-cli/` | Terminal client and headless CLI |
| `nuo-desktop/` | `../runnuo-release/nuo-desktop/` | Desktop application |
| `nuo-lib/` | Same checkout | Shared protocols, SDKs and worktree tooling |
| `nuo-agent/` | Same checkout | Agent execution, context, permissions and child tasks |
| `nuo/` | Same checkout | Distribution and installer |
| `providers/*/` | One repository per package | Model providers |
| `tools/*/` | One repository per package | Tools such as Web and Filesystem |
| `roles/*/` | One repository per package | Declarative role definitions |
| `apps/` | Reserved | Future application packages |

Each application pair shares Git objects and refs. The two directories
have independent files, indexes and build outputs. The primary checkout
uses branch `main` and release dependencies. The linked checkout uses
branch `local` and sibling sources. Desktop also uses `../optics` relative
to this workspace. Check actual branches with `git -C nuo-server worktree list`.

## Daily work

Open the linked checkout directly in your usual editor or terminal.
Confirm the branch before editing. For example, from the workspace root:

```sh
cd nuo-server
git status --short --branch
git worktree list
```

Expect branch `local`. After a fresh checkout or dependency sync, run
`python3 scripts/dev.py setup` followed by `python3 scripts/dev.py doctor`.
Keep the generated lockfile and local Netune pin adjustments unstaged.

## Workspace files

The root README and agent instructions are links into `nuo-lib/scripts/workspace/`.
Both roots must be kept together. The primary checkouts contain the shared
Git directories used by the linked development checkouts.

## Promotion

Review changes on both branches before merging. When a linked local
checkout exists, the installed pre-commit hook blocks ordinary commits
on main. It cannot prevent file edits. For an intentional promotion,
review the staged diff and use `git -c nuo.promote=true commit` once.
Preserve any pending work before synchronizing the branches.

See the [worktree guide](nuo-lib/docs/dev/guides/worktrees.md) for setup
and the [Server engineering index](nuo-server/docs/dev/index.md)
for the scout handoff.
