# Independent server plugin repositories

This SDK covers server packages. CLI and Desktop own their local presentation extensions. See [ADR-0030](../../adr/0030-server-and-client-plugins.md).

A directory containing one `provider.toml`, `tool.toml` or `role.toml` is one source repository. The manifest ID names the installation directory. Use `nuo-provider-<id>`, `nuo-tool-<id>` or `nuo-role-<id>` for the repository and the Rust package, when present. Each plugin owns its version, test cases, dependencies and release cadence. No parent workspace or other plugin checkout is required.

## Local development

Select a compatible SDK checkout and a built server. Run in the plugin repository.

```sh
export NUO_LIB=/path/to/nuo-lib
export NUO_TEST_SERVER_BIN=/path/to/nuo-server
python3 "$NUO_LIB/scripts/plugin.py" test
```

Python 3.11+ is required. Rust plugins pin a toolchain and commit a lockfile. WASM hooks also require the `wasm32-unknown-unknown` target and Node.js 22+. Declarative providers and roles require neither compiler.

- `configure` generates an ignored `.cargo/config.toml` with path overrides for the SDK crates declared by the package. This permits locked builds before registry publication. Run again after moving either checkout. Custom configurations are never overwritten.
- `build` stages the manifest and runtime assets in `dist/<id>`. It does not install or approve the package.
- `test` additionally runs Rust tests, offline hook cases or a stdio v2 handshake, and checks the package before and after a server pack round trip in an isolated home. Use trusted source code since this runs native build scripts, binaries and tests.

Provider Rust sources live directly in `src/`. Each guest exports hooks with `export_provider!`. The JavaScript harness supplies mock HTTP responses, a fixed clock and deterministic randomness. It never requires provider credentials. Native tools declare available calls in `tool.toml` and maintain the detailed descriptors in `src/descriptors.json`. Roles select packages in `dependencies.tools` and individual calls in `capabilities.tools`.

CI pins the server's reusable validation workflow and the source revisions it checks out. Publish those revisions before enabling a plugin repository's remote CI. The generated Cargo overrides, build products, plugin installations and credentials stay out of Git.
