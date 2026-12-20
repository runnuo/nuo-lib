---
id: ADR-0004
title: "The server owns the provider catalog, control-plane hooks see the live ledger, and the usage ABI has one shape"
status: accepted
date: 2026-12-05
scope: [nuo-protocol, nuo-provider, nuo-plugin-host, nuo-server, provider-plugins, nuo-cli]
superseded_by: null
negative_knowledge: true
---

# 0004. The server owns the provider catalog, control-plane hooks see the live ledger, and the usage ABI has one shape

- Status: Accepted
- Date: 2026-12-05
- Amends: ADR-0001

---

## Context and Problem Statement

ADR-0001 made every provider surface a Provider Plugin package (initially embedded or installed; today installed only). Three seams were still built on the assumption that the client and the
host each carried their own copy of provider knowledge:

1. **Onboarding was client-owned.** `nuo-cli` carried a compiled
   `PROVIDER_PRESETS` table and a 600-line `BuiltinProviderDefaults` catalogue.
   The server could route nineteen packages, but the add-connection chooser
   offered only the nine hardcoded official surfaces. A newly installed plugin —
   including `opencode-go` and `opendesign-go` — was invisible until a client
   release recompiled the table. The client's table had also drifted from the
   packages (retired model ids, missing session headers), which is exactly the
   two-sources-of-truth defect ADR-0001 exists to end.
2. **Control-plane hooks were evaluated against an absent ledger.** The quota and
   catalog call sites passed `None` for persistence into
   `load_admitted_wasm`, which mapped `None` to `Pending` for every plugin that
   requires Admission. `/provider approve` recorded a grant, `/provider list`
   reported `trusted`, and the hook still failed with "blocked by Admission
   (pending)". The data-plane pipeline used the live handle and worked, so the
   defect looked like a provider bug rather than a host bug.
3. **The usage payload had no single shape.** The host tried
   `ProviderUsage` and then `ProviderQuotaData`; packages returned a third shape
   (`{"kind": "periodic", "windows": [...]}`). A lax `ProviderUsage` deserialize
   accepted that object, ignored every field, and reported an empty usage. The
   fallback was unreachable in practice, and `windows` was never the host's
   `buckets`.

Each defect is the same failure mode at a different layer: **a fact owned by the
server was duplicated in the client or omitted from the call that needed it.**

## Architectural Decisions

### 1. The server is the only owner of the available-provider catalogue

The provider catalogue rides the provider-picker snapshot as
`ProviderPickerSnapshot::templates: Vec<ConnectionTemplateSpec>` — one ordered
entry per installed Provider Plugin surface:

```text
id, label, description, protocol, models, default_url, user_agent, auth,
default_login_method
```

The entry is projected server-side from each package's `ModelProviderSpec` and
manifest. The client renders its add-connection chooser from this snapshot and
sends the chosen `id` to the existing `AddConnection`; it carries no provider
table of its own. User-declared endpoints from `model_providers.toml` are
connection targets, not curated package templates, and are excluded.

The wire representation is additive: clients that predate the field omit it
from requests and receive a snapshot without templates; clients that read it
render exactly the server's catalog. `nuo-view` keeps only the
client-owned generic `custom` template.

### 2. Control-plane hooks require a live persistence handle

`load_admitted_wasm`, `fetch_plugin_usage`, and `fetch_plugin_catalog` take
`&PersistenceHandle`; there is no `None` arm. Admission is always evaluated
against the same durable ledger `/provider approve` writes. An embedder that
genuinely has no datastore cannot call them, which is the correct constraint:
a hook the host cannot admit is not a hook it should run.

The data-plane pipeline already used the live handle; the type now makes that
fact uniform across both directions.

### 3. One usage payload: `ProviderUsage`

`fetch_usage` returns a `ProviderUsage` object. The guest SDK exposes
`Usage`, `Quota`, `Periodic`, `Bucket`, `Balance`, `Composite`, and `WindowKind`
builders so a package writes the shape once. The host deserializes only that
shape and names a bare quota object as an error.

The host's `provider_abi_contract` integration test serializes every guest
variant and deserializes it into `nuo_protocol::ProviderUsage`, asserting the
same fields and meanings. A rename or a `windows`/`buckets` drift fails the test
instead of producing an empty quota at runtime.

### 4. Package inventory belongs to the package repositories

Provider, tool, and role packages live in their owning ecosystem repositories.
Each repository builds and stages its own package; installation, digest
verification, and Admission are performed by the server's public control plane
(`nuo-server plugin install` / `nuo-server plugin approve`). The `nuo-lib` fixture catalog is
test-only and is not a second user-facing distribution.
`NUO_REQUIRE_FIXTURE_PROVIDERS=1` gates the test fixture catalog: a fixture
that declares `[wasm]` but ships no module is a build error.

## Normative Invariants Established

- **[INV-PROV-17] The client carries no provider catalogue**: an
  add-connection chooser row comes from the server's projected
  `ProviderPickerSnapshot.templates`; no compiled list of provider ids, labels,
  endpoints, `user_agent`, auth, or seed models exists in a client crate.
  Enforced by `nuo-view` having no `PROVIDER_PRESETS`/`BuiltinProviderDefaults`
  and by the server projection tests.
- **[INV-PROV-18] Admission is evaluated against the live ledger**: a
  control-plane hook takes a `&PersistenceHandle`; there is no path that maps an
  absent handle to `Pending` or `NotRequired`. Enforced structurally by the
  signature and by `builtin_providers::an_approved_installed_hook_reaches_its_sandbox`.
- **[INV-PROV-19] One usage payload shape**: every `fetch_usage` result is a
  `ProviderUsage`; a bare quota object is a named error. Enforced by
  `provider_abi_contract` and by the SDK builders.
- **[INV-PROV-20] A packaged seed resolves**: every id in a package's `models`
  is registered by some shipped package's `[[baselines]]` (its own or a vendor
  package's), or the package does not seed it. Enforced by
  `provider_registry::tests::packaged_seed_models_resolve_with_their_declared_wire_format`.
- **[INV-PROV-21] The provider catalogue is sorted by display label**: the
  server emits display order; a client does not re-sort. Enforced by
  `provider_registry::tests::provider_catalog_is_the_live_package_set`.

## Consequences & Trade-offs

- **Positive**: installing or removing a package changes what every client can
  offer without a client release. The add-connection flow cannot drift from the
  runtime. The admission gate is honest for installed packages, which is the
  only place it can be exercised. A quota shape mismatch is a test failure, not
  an empty dashboard.
- **Negative & Incurred Costs**:
  - The client must handle a catalogue that arrives after the chooser opens.
    It renders the cached answer and re-renders on the reply; an empty
    catalogue renders the "install a package" empty state rather than a
    hardcoded list.
  - A provider package now has to keep its `models` and `[[baselines]]` in
    agreement. The package set was audited in this change; several seeds
    (`hy4-preview`, `kimi-k3-1`, the CommandCode namespaced ids, the
    Antigravity Claude/GPT rows, Qoder's proprietary ids, Kimi `k3`) gained
    explicit rows, and the OpenCode Zen promotional free tiers were removed
    from the offline seed.
  - `PROTOCOL_VERSION` moved to 41, so a mixed-version pair is refused at the
    handshake. That is the existing protocol-only compatibility policy, not a
    new one.

## Discarded Alternatives (Negative Knowledge)

### Alternative A — keep the client presets and generate them from the package tree at build time

Rejected. It is still a client release gate: a package installed after the
client was built cannot appear. It also recreates the duplicated data that had
already drifted, only with a generator that must know the server's package
layout.

### Alternative B — let the client scrape `/provider list` text

Rejected. The command output is a human reading, not a contract. It omits
auth mode, seed models, endpoint algebra, and `needs_url`/`needs_model`, and a
presentation change would become a protocol break.

### Alternative C — keep the `ProviderQuotaData` fallback and normalize `windows` on the host

Rejected. A fallback is only safe when the two shapes are distinguishable. A
lax `ProviderUsage` is not, so the fallback was dead code that hid the bug. One
shape plus a guest SDK builder makes the contract checkable; a host-side
normalizer would keep vendor-shaped JSON in the core.

### Alternative D — pass `Option<&PersistenceHandle>` and treat `None` as "not required"

Rejected. "No datastore" is not evidence that a plugin needs no admission. The
only safe absent-handle answer is "cannot admit", and the type should say so.
Making the handle mandatory is the smallest expression of that rule.

## Links

- ADR-0001: provider semantics live in Provider Plugins.
- `docs/how-to/provider-plugins.md`: manifest, hook payloads, session headers,
  rate cards.
- `docs/reference/wire-protocol.md`: provider-picker snapshot transport.
- `nuo-lib/crates/nuo-protocol/src/events/provider.rs`: `ConnectionTemplateSpec` /
  `ProviderPickerSnapshot`.
