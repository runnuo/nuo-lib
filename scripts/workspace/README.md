# Runnuo development workspace

Start in the directory containing the repositories. This directory is a
workspace for independent Git repositories. Run Git commands in the
repository you intend to change.

## Repository map

| Daily development | Primary checkout | Responsibility |
| --- | --- | --- |
| `nuo-server-local/` | `nuo-server/` | Daemon, sessions, collaboration, scheduling and plugin hosting |
| `nuo-cli-local/` | `nuo-cli/` | Terminal client and headless CLI |
| `nuo-desktop-local/` | `nuo-desktop/` | Desktop application |
| `nuo-lib/` | Same checkout | Shared protocols, SDKs and worktree tooling |
| `nuo-agent/` | Same checkout | Agent execution, context, permissions and child tasks |
| `nuo/` | Same checkout | Distribution and installer |
| `providers/*/` | One repository per package | Model providers |
| `tools/*/` | One repository per package | Tools such as Web and Filesystem |
| `roles/*/` | One repository per package | Declarative role definitions |

Each application pair shares Git objects and refs. The two directories
have independent files, indexes and build outputs. The primary checkout
uses branch `main` and release dependencies. The linked checkout uses
branch `local` and sibling sources. Desktop also uses `../optics` relative
to this workspace. Check actual branches with `git -C nuo-server worktree list`.

## Daily work

Open the linked checkout directly in your usual editor or terminal.
Confirm the branch before editing. For example, from the workspace root:

```sh
cd nuo-server-local
git status --short --branch
git worktree list
```

Expect branch `local`. After a fresh checkout or dependency sync, run
`python3 scripts/dev.py setup` followed by `python3 scripts/dev.py doctor`.
Keep the generated lockfile and local Netune pin adjustments unstaged.

## Promotion

Review changes on both branches before merging. When a linked local
checkout exists, the installed pre-commit hook blocks ordinary commits
on main. It cannot prevent file edits. For an intentional promotion,
review the staged diff and use `git -c nuo.promote=true commit` once.
Preserve any pending work before synchronizing the branches.

See the [worktree guide](nuo-lib/docs/dev/guides/worktrees.md) for setup
and the [Server engineering index](nuo-server-local/docs/dev/index.md)
for the scout handoff.
