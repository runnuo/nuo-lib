# Runnuo development workspace

Start in the directory containing the repositories. This directory is a
workspace for independent Git repositories. Run Git commands in the
repository you intend to change.

## Start a development session

```sh
./dev check
./dev server
```

The second command opens Codex in **nuo-server-local**. Use `./dev cli` or
`./dev desktop` for the other applications. Use `./dev workspace` for a
session spanning repositories. Supply a command to run it instead of Codex.

```sh
./dev server git status --short --branch
./dev server python3 scripts/dev.py setup
./dev server python3 scripts/dev.py doctor
./dev cli bash
./dev workspace git -C nuo-agent status --short
```

Run setup in each linked checkout before the first build and after syncing
release dependencies. Review generated changes to Cargo.toml and Cargo.lock.
Keep local Netune version changes and the generated lockfile unstaged.
Run Cargo from the selected checkout so it reads the correct configuration.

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

## Protection and limits

The launcher requires Linux, Bubblewrap (`bwrap`), Python 3.11+ and all
three checkout pairs. It checks roots, branch names and shared Git
directories before running anything. It exits on mismatch. Inside the
launched process and its children, all three primary checkout directories
are mounted read-only. Shared `.git` directories remain writable for local
commits. This protects against mistaken source edits, not arbitrary Git
operations. Other paths, already running sessions and outside editors are
unaffected. Start the editor or agent through the launcher for protection.

When the repository hook is installed and a linked `local` branch exists,
the pre-commit hook also refuses ordinary commits on `main`. It does not
block file edits, fast-forwards or direct ref updates. Preserve the hook
chain if using a custom Git hooks directory.

## Review and promotion

Use a separate terminal outside the protected session for an intentional
promotion. Inspect both worktrees first. Save outstanding work, review
the local commits and resolve conflicts individually. Do not copy the
generated development lock into a release. For example, from this root
with clean worktrees and reviewed commits on local, run each step separately.

```sh
git -C nuo-server status --short --branch
git -C nuo-server-local status --short --branch
git -C nuo-server log --oneline main..local
git -C nuo-server merge --squash local
git -C nuo-server diff --cached
```

Verify the release dependencies and run the relevant tests. Only after
review, commit with a one-command promotion flag. All other checks still run.

```sh
git -C nuo-server -c nuo.promote=true commit
```

A squash does not preserve the local commits as ancestors. Before aligning
local with main, keep a recovery ref to the old local tip and verify that
no work is outstanding. Repeat local setup before development resumes.

## Restore the workspace entry points

The root files are links to versioned originals in
`nuo-lib/scripts/workspace/`. From a new workspace, follow the
[worktree guide](nuo-lib/docs/dev/guides/worktrees.md) to create each pair
and install hooks in both checkouts. Then run the following commands.

```sh
nuo-lib/scripts/workspace/dev install
./dev check
```

Installation preserves existing unrelated files. The guide also covers
dependency validation, platform prerequisites and release preparation.
For current scout development, see the
[Server engineering index](nuo-server-local/docs/dev/index.md).
