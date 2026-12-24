# Release and development worktrees

The three application repositories share [the worktree checker](../../../scripts/worktree.py). Each application owns its Cargo manifest, lockfile, sibling template and release. Both workspaces use the checker in `runnuo/nuo-lib`. Direct Cargo builds of a release checkout have no dependency on that checkout.

| Source | Primary checkout and CI | Linked checkout on branch `local` |
| --- | --- | --- |
| Nuo libraries | Git tags and locked commits | `../nuo-lib` |
| Agent, for Server and Desktop | Git tag and locked commit | `../nuo-agent` |
| Optics, for Desktop | Pinned Git sources, static libraries | `../../optics`, shared libraries from its Meson build |
| Netune | Git tag compatible with the published libraries | Git tag selected by the sibling library manifest |
| Cargo output | Own `target/` | Own `target/` |
| Root lockfile | Reviewed and committed | Generated and kept unstaged |

## First setup

Use Python 3.11+, Git and the host Rust toolchain. In a common parent
directory, keep the primary application checkouts in `runnuo-release/` and
their linked checkouts alongside `nuo-lib` and `nuo-agent` in `runnuo/`.
Desktop needs `optics/` in the common parent. Both copies of each application
have the same directory name. Check the branch to tell them apart.

Run once per application from the common parent with the primary repository
already cloned. For existing worktrees, skip creation. If the local branch
already exists, omit `-b` and specify `local` instead of `main` after the path.

```sh
host=nuo-server
(cd "runnuo-release/$host" && python3 scripts/dev.py setup)
git -C "runnuo-release/$host" worktree add -b local "../../runnuo/$host" main
cd "runnuo/$host"
python3 scripts/dev.py setup
python3 scripts/dev.py doctor
cargo check --locked --workspace --all-targets
```

Use `host=nuo-cli` or `host=nuo-desktop` for the other applications. Run Cargo from the selected checkout so Cargo reads its configuration. Avoid cross-worktree `--manifest-path` invocations.

Setup creates a missing local `.cargo/config.toml` from `.cargo/nuo-local.toml`. Keep personal linker settings under `[target]`. On template changes, compare the two files, merge the patch and environment tables explicitly, then rerun setup. A primary checkout can keep linker settings but must resolve the release graph.

Netune types cross the WebSocket interface. Cargo cannot retag the same Git source with a patch. Local setup therefore aligns the direct Netune and netune-egress tags in the host's working manifest with the sibling library, then lets Cargo regenerate the local lockfile. Review both diffs. Only the release checkout owns version changes. Never stage the local pin or lockfile. Use `git add -p` to isolate unrelated manifest edits. Keep generated changes visible to Git.

Setup installs a repository hook launcher without changing the global hooks path. If a custom hooks directory is active, its pre-commit must forward to the current Git directory's `hooks/pre-commit`, or invoke the tracked `.githooks/pre-commit` directly. Existing custom hooks are preserved. CI validates the committed graph independently.

## Daily work and promotion

- Run `python3 scripts/dev.py doctor` for an offline locked check. Run `setup` again after changing dependency declarations or sibling versions. A mismatch requires reviewing the source, tag or template before continuing.
- Run `python3 scripts/dev.py verify-graph` and `python3 scripts/check_architecture.py` in each affected checkout. The first checks resolved paths and unique revisions. The second checks allowed direct dependencies and runtime boundaries.
- Test changes in the linked checkouts. Run the following commands from a linked application directory. They use temporary daemon state and require built local binaries.

```sh
(cd ../nuo-server && cargo build --locked --bin nuo-server)
(cd ../nuo-cli && cargo build --locked --bin nuo && python3 ../nuo-server/scripts/check_wire.py --peer python3 scripts/check_wire.py)
(cd ../nuo-desktop && python3 ../nuo-server/scripts/check_wire.py --peer python3 scripts/check_wire.py)
```

When a linked local checkout exists, the installed hook rejects a normal
commit on main. For an intentional promotion, review the staged changes and
run `git -c nuo.promote=true commit`. Do not
persist that setting. The flag leaves dependency and config checks enabled.

Publish shared libraries before promoting an application that requires them. Update Agent's library tag before releasing Agent. Apply reviewed application commits in the primary checkout, align the direct Netune pin with the published library and refresh the canonical lockfile using `cargo metadata --format-version 1`. Inspect the diff, verify the graph, then run locked checks and the host's test suites. Synchronize each local branch with main after preserving pending work. Reapply setup there. The two checkouts have independent working files and indexes.
