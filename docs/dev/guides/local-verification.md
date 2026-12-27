# Local Verification (`nuo-lib`)

Use the smallest test that reproduces the behavior. Keep implementation checks beside the code under `#[cfg(test)]`. Use one `tests/integration/main.rs` entry per package for public API interactions. Put real process scenarios under `tests/e2e/main.rs` in packages that ship binaries. Keep helpers local until multiple suites actually share them.

The [model adapter integration suite](../../../crates/nuo-model-wire/tests/integration/main.rs) drives the public Provider contract over loopback HTTP. Use synthetic credentials and validate both the outgoing request and the decoded result. Consumers own full application processes.

## Local checks

Install `cargo-nextest` and run from this repository. The [profiles](../../../.config/nextest.toml) isolate each test in a separate process, bound its runtime and disable retries. A test must pass alone, without relying on another test's initialization. Use disposable storage and private endpoints. Keep user credentials and live services out of automated runs.

```sh
cargo nextest run --locked --workspace --profile unit
cargo nextest run --locked --workspace --profile integration
cargo test --locked --workspace --doc
```

Build external prerequisites before starting a suite. Test functions must not invoke Cargo. Document the command for every gated test and keep its invocation in the owning workflow.

## Scenario evidence

Run the [shared scenario checks](../../../conformance/README.md) from this workspace.
The default suite exercises portable contract vectors without checking out any host.

```sh
python3 -B -m unittest discover -s conformance
python3 -B -m conformance --require workflow=L1
```

Add the relevant host suites in the same invocation to verify runtime or plugin requirements.
Keep the generated Markdown and JSON reports together with the build artifacts.
