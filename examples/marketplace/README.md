# Verify Third-Party Plugin Isolation with a Static Computation Tool

[Sealed Math](tool.toml) exports only `sealed_math`. It accepts two integers in the range −1,000,000 to 1,000,000 and returns their product. On startup, the [test program](probe.c) attempts to open a file, spawn a process, and open a network socket; it proceeds with the handshake only if all three receive `EPERM`. Acceptance also passes the path of a temporary sentinel file to confirm that reading, writing, and creating new files are all denied.

## Run automated acceptance directly

Run from the `nuo-lib` directory. Requires sibling checkouts of `nuo-agent`, `nuo-server-local`, and `nuo-cli-local`, along with the [conformance toolchain](../../conformance/README.md). This instance currently requires Linux x86_64, a C toolchain supporting `cc -static`, Bubblewrap, unprivileged user namespaces, and seccomp. Development verification used Bubblewrap 0.11.2. L3 cannot be reached without these isolation prerequisites:

```sh
python3 -B -m conformance --suite protocol --suite server --require marketplace=L3
```

The [four process tests](../../../nuo-server-local/tests/e2e/marketplace.rs) install the tool, configure a `^1` version constraint for a test role, and invoke the tool through a loopback model. After a restart, it still computes `6 × 7 = 42`. The remaining tests cover initial approval, revocation before invocation, binary replacement, revocation after tampering, rejecting incompatible upgrades while keeping the previous version, and re-approval after compatible upgrades. No model keys are required.

## Manually inspect installation and authorization

The commands below build only this repository's sample source. When handling an external release package, inspect the prebuilt bundle directly instead of running a publisher's install or build scripts, and never run `bin/sealed-math` directly. This walkthrough uses matching `nuo-server` and `nuo` binaries on `PATH`. Confirm that no other `NUO_*_DIR` overrides are set:

```sh
demo=$(mktemp -d)
export NUO_HOME="$demo/instance"
pkg="$demo/sealed-math"
python3 -B examples/marketplace/stage.py "$pkg"
nuo-server plugin check "$pkg"
nuo-server run --zero-tcp &
server_pid=$!
```

Wait until `nuo status --check` succeeds, then run the next two commands. `--isolated` requires a standalone `isolated-stdio` package. Before installation, the manifest and binary are pinned inside a private directory and re-verified by the daemon. Plain `stdio` packages are rejected even if they declare `confined = true`:

```sh
nuo-server plugin install "$pkg" --isolated
nuo-server plugin list --json
```

Verify `id`, `version`, `runtime`, and `digest`, confirming that the digest matches `plugin check`. On initial install, `admission` should be `pending`. Only after verifying that you trust the inspected contents should you run the approval command below. Approval binds to the digest; after approval, a role still needs to select the tool in a new session:

```sh
nuo-server plugin approve tool sealed-math
nuo-server plugin list --json
```

The approval command selects the tool by ID and the server hashes the installed contents at execution time, so avoid concurrent installs between inspection and approval. After approval, confirm that `admission` is `trusted` and the digest still matches what you inspected. If it differs, revoke immediately and inspect the install directory.

To test an upgrade, edit the temporary copy. The command below bumps only the sample version. Check the new digest and `digest_changed`; the previous approval must no longer apply:

```sh
sed -i 's/version = "1.0.0"/version = "1.0.1"/' "$pkg/tool.toml"
nuo-server plugin check "$pkg"
nuo-server plugin install "$pkg" --isolated --force
nuo-server plugin list --json
```

When finished, revoke, uninstall, and stop the temporary instance:

```sh
nuo-server plugin revoke tool sealed-math
nuo-server plugin uninstall tool sealed-math
kill -TERM "$server_pid"
```

## Scope

This example verifies installing, executing, and upgrading a local third-party static tool. The tool receives only explicit arguments and returns bounded text. Arguments may still contain sensitive data, and both tool descriptions and outputs must be treated as external input. This sample parses only the compact JSON required for testing; general plugins should use a full JSON parser.

Plain `stdio` tools still run under the host account. This verification does not cover plain `stdio` tools, online marketplaces, signatures, or publisher identity authentication. See [server isolation rules](../../../nuo-server-local/docs/how-to/isolated-tools.md) and the [manifest contract](../../crates/nuo-protocol/src/plugin/isolated.rs).
