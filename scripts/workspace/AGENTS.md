# Runnuo workspace

This directory groups independent Git repositories. Read README.md here.
After starting or resuming, run `./dev check` and inspect the relevant
`git worktree list` and `git status --short --branch` before editing.

| Development | Release only |
| --- | --- |
| nuo-server-local | nuo-server |
| nuo-cli-local | nuo-cli |
| nuo-desktop-local | nuo-desktop |

Use the local column for every development edit, including docs and tests.
Use `./dev server COMMAND ...`, `./dev cli COMMAND ...`, or
`./dev desktop COMMAND ...` for protected commands. For patches from this
root write explicit paths such as `nuo-server-local/src/...`.
Use the single checkout of libraries, Agent, tools, providers and roles.
If a branch or path does not match, inspect it before making changes.
Never silently fall back to a release checkout or discard uncommitted work.
Change main only for an explicitly requested promotion, release or sync.
