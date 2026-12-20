---
id: ADR-0008
title: "The plugin ABI is one compiled crate: typed hooks, one guest SDK, verified inventory"
status: accepted
date: 2026-12-06
scope: [nuo-plugin-sdk, nuo-plugin-host, nuo-tool, nuo-protocol, nuo-server, provider-plugins, tools]
superseded_by: null
negative_knowledge: true
---

# 0008. The plugin ABI is one compiled crate: typed hooks, one guest SDK, verified inventory

- Status: Accepted
- Date: 2026-12-06
- Amends: [ADR-0001](0001-provider-semantics-live-in-provider-plugins.md)
  ("payloads are versioned serde types owned by one crate"; "Still missing"),
  [ADR-0004](0004-server-owned-provider-catalog-and-usage-abi.md)
  (§3 and `[INV-PROV-19]`: the usage shape)

---

## Context and Problem Statement

ADR-0001 decided that the hook interface is "versioned `serde` types owned by
one crate, so the host and the guest SDK cannot drift". That was true of one
payload. The rest of the contract existed four times:

1. **Host**: `json!({...})` literals per call site and local DTOs
   (`WasmReshapedEnvelope`, `WasmSignedRequest`, `WasmTransformedFrame`,
   `PluginCatalogModel`, `WasmClassifiedError`, `PluginHttpRequest`).
2. **Provider guest SDK** (`providers/_sdk`): string hook names, `Value` inputs
   read with `.get("base_url")`, and mirrors (`ErrorKind`, `Usage`, `Bucket`, …)
   kept equal "by value".
3. **Former tool guest SDK** (`crates/nuo-plugin-sdk`): historically carried a
   second HTTP type set; today the SDK is provider-only and Tool Plugins speak
   stdio v2 through `nuo-tool::plugin_protocol`.
4. **`docs/reference/nuo-plugin.wit`**: a Component-Model description that
   nothing generated from or checked against, already wrong about the tool SDK.

The drift was not hypothetical. With the typed ABI in place, the compiler and
the new native tests surfaced, in shipped packages:

- **DeepSeek** emitted `"thinking": true` into a field the host decodes as the
  `ReasoningSupport` enum, so every catalogue refresh failed to decode.
- **Qoder** declared `reshape_body`, `encode_body`, and `sign_request` and
  advertised "COSY-signed" requests. `encode_body` and `sign_request` returned
  their input unchanged and no headers; `reshape_body` wrapped the whole hook
  input (`{body, model, project}`) as the upstream body.
- `sign_request`'s `url` output was accepted and never applied, and
  `http_request` with `use_connection_auth` and no credential was silently sent
  unauthenticated.
- The guest SDKs leaked every host-written buffer and freed guest output with a
  length different from its allocation.

Only one of the ten hook crates had a test. ADR-0001 called native testability
"a hard requirement".

## Architectural Decisions

**The provider hook contract is the `nuo-plugin-sdk::abi` module. The host
sandbox (`nuo-plugin-host::wasm`) and the guest SDK (`nuo-plugin-sdk`) compile
against the same payload types. Provider hooks are typed end to end, a module
declares the hooks it implements, and every shipped hook crate is tested
natively. Native Tool Plugins use a separate newline-delimited stdio v2
contract owned by `nuo-tool` and served by its `plugin-runtime` feature.**

> Consolidated per ADR-0019: the ABI lives inside `nuo-plugin-sdk`, the sandbox
> lives inside `nuo-plugin-host::wasm`, and the tool runtime lives inside
> `nuo-tool` behind a feature.

### Subsystem Boundaries & Structural Changes

- **`nuo-plugin-sdk::abi`** (`serde` + `serde_json` only, builds for the host and
  `wasm32-unknown-unknown`): export and import names, status codes, `Outcome`
  (`{"ok": ...}` / `{"err": ...}`), and the versioned provider hook request /
  response payloads.
- **`nuo-plugin-sdk`**: provider guest SDK re-exporting `abi`, providing typed
  handler macros, memory alloc/dealloc with exact buffer ownership, and native
  in-process test harnesses.
- **`nuo-plugin-host::wasm`**: provider WASM sandbox compiling directly against
  the same ABI types, validating declared hook exports (`nuo_provider_hooks`) at
  load time and enforcing `use_connection_auth` fail-closed semantics. The
  legacy role-private tool sandbox is removed (ADR-0007).
- **Tool Plugins** are native stdio v2 processes. Their wire types live in
  `nuo-tool::plugin_protocol` and the guest-side process runtime lives in
  `nuo-tool::plugin_runtime` behind the `plugin-runtime` feature.
- **Native test coverage**: every shipped WASM provider hook crate compiles and
  runs unit tests natively on the host against the exact ABI structs.

### Normative Invariants Established

- **[INV-ABI-01] Single compiled contract**: `nuo-plugin-sdk::abi` is the sole
  definition of provider WASM hook names, wire envelopes, and payload schemas
  for both `nuo-plugin-host::wasm` and `nuo-plugin-sdk`; `nuo-tool::plugin_protocol` is
  the sole definition of the stdio v2 tool contract.
- **[INV-ABI-02] Declared hook verification**: every hook declared in
  `provider.toml` must be exported by the compiled guest module and verified
  against frozen ABI v1 fixtures in CI.

## Consequences & Trade-offs

- **Positive**: schema drift between host and guests becomes a compile-time
  error; native unit tests execute in milliseconds without spinning up `wasmi`.
- **Trade-off**: changing an ABI payload requires a coordinated workspace edit
  across `nuo-plugin-sdk` (ABI + SDK) and `nuo-plugin-host::wasm`, while
  preserving backwards compatibility for frozen ABI v1 binaries (see ADR-0013
  and ADR-0016).

## Discarded Alternatives

- **Keeping a hand-maintained `.wit` file alongside ad-hoc JSON maps**: drifted
  almost immediately and caught zero type mismatches at compile time.
- **Keeping a separate tool guest SDK in `nuo-plugin-sdk`**: duplicated the
  allocator and host-call layer for a runtime that is no longer shipped; Tool
  Plugins use the typed stdio v2 contract instead.
