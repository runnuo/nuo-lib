---
id: ADR-0005
title: "Model wire adapters are one crate; the server owns no provider"
status: accepted
date: 2026-12-05
scope: [nuo-protocol, nuo-provider, nuo-model-adapters, nuo-wire, nuo-server, provider-plugins]
superseded_by: null
negative_knowledge: true
---

# 0005. Model wire adapters are one crate; the server owns no provider

- Status: Accepted (naming amended by ADR-0014: adapters are `nuo-model-adapters`; `nuo-wire` is the client/server contract)
- Date: 2026-12-05
- Amends: [ADR-0001](0001-provider-semantics-live-in-provider-plugins.md)

## Context

Splitting adapter code by vendor protocol crate created a prefix with several
meanings and repeated dependencies while partitioning only an enum
(`WireProtocol`). At the same time, provider definitions must not become a
privileged built-in path inside the server.

## Decision

1. **One adapter crate, one module per `WireProtocol`.** `nuo-model-adapters`
   owns OpenAI Chat Completions, OpenAI Responses, Anthropic Messages, Google
   GenerateContent, Google Interactions, and standard remote-catalog parsers.
   `nuo-wire` owns the Wire 48 client/server envelopes and framing (ADR-0014).
2. **Port/adapter separation.** `nuo-provider` owns provider contracts,
   credentials, transport, and specs; `nuo-model-adapters` owns wire encoding
   and parsing; `nuo-plugin-host` bridges Provider Plugin hooks into the
   pipeline.
3. **No built-in provider registry.** `nuo-provider` has no static provider
   table and no native OAuth vendor registration. It resolves installed
   Provider Plugins and user-declared `model_providers.toml` definitions only.
4. **No provider bytes in the server binary.** Production hosts load installed
   packages from `$XDG_CONFIG_HOME/nuo-server/providers/`. The `nuo-provider-fixtures`
   crate is test-only; its fixture catalog is never embedded in a production
   server.

## Consequences

- One crate answers what wire protocols the runtime speaks, and adding a
  protocol without its adapter is a build/test failure.
- Provider behavior and catalog entries can only come from packages or explicit
  user declarations.
- Plugin repositories own build/staging; the server owns install, digest, and
  Admission.
