---
id: ADR-0001
title: "Provider semantics live in Provider Plugins"
status: accepted
date: 2026-12-03
scope: [nuo-protocol, nuo-provider, nuo-model-routing, nuo-persistence, nuo-plugin-host, provider-plugins]
superseded_by: null
negative_knowledge: true
---

# 0001. Provider semantics live in Provider Plugins

- Status: Accepted (updated 2026-12-17: provider packages are external artifacts; the fixture catalog is test-only)
- Date: 2026-12-03

## Context

Vendor-specific provider behavior (endpoint identity, User-Agent, request/response
shape, stream rewriting, catalog, quota, OAuth declaration, model baselines, and
pricing) used to live in native host crates alongside a plugin path. Two
execution paths drifted: native code held the hard cases while hooks could be
accepted and never executed, and clients carried provider tables that drifted
from the runtime.

## Decision

**Exactly one execution path exists for provider semantics: Provider Plugin
packages loaded by `nuo-plugin-host`.**

A provider package is a directory containing:

- `provider.toml` — identity, root URL, wire protocol, catalog source, models,
  baselines, pricing, auth declaration, optional transport profile, and declared
  WASM hooks/permissions.
- optional `plugin.wasm` — a Core WASM module compiled for
  `wasm32-unknown-unknown`, executed in the bounded provider sandbox (`nuo-plugin-host::wasm`).

`nuo-model-wire` owns shared codecs and transport. The server assembles the
registry and uses `nuo-model-routing` to resolve connections, credentials and
catalog data. `nuo-plugin-host` validates, admits and runs packages.

Each provider is an independent repository. The server owns its regression
samples under `tests/fixtures/providers`. Production packages are installed
through the public plugin interface.

## Boundaries

| Concern | Owner |
| :--- | :--- |
| Wire protocols and IR | `nuo-protocol`, `nuo-model-wire` |
| Guest contracts and hook exports | `nuo-provider-sdk` |
| Package load, digest, Admission, hooks | `nuo-persistence`, `nuo-plugin-host` (including `::wasm`) |
| Routing and picker projection | `nuo-model-routing` |
| Vendor behavior | Provider Plugin package |

Runtime decision code must not name a vendor: vendor ids, endpoints, headers,
models, prices, and hooks belong to the package manifest or WASM module.

## Consequences

- Installing or updating a provider package changes the live catalog and
  behavior without changing the server binary.
- Hook bugs become integration failures in the sandbox rather than drift between
  a native implementation and a decorative plugin path.
- Provider packages must carry their own metadata; a missing declaration is a
  validation error, not a hidden host fallback.
