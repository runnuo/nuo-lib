---
id: ADR-0014
title: "Ownership of the client wire contract and model adapters"
status: accepted
date: 2026-12-08
scope: [nuo-protocol, nuo-wire, nuo-model-adapters, nuo-inference-wire, nuo-provider, nuo-client]
superseded_by: null
negative_knowledge: true
---

# 0014. Ownership of the client wire contract and model adapters

- Status: Accepted (implemented and consolidated 2026-12-13)
- Date: 2026-12-08
- Amends: [ADR-0005](0005-wire-adapters-are-one-crate.md) (renaming the unified vendor adapter crate to `nuo-model-adapters`)

## Context and Problem Statement

The current package named `nuo-wire` implements vendor adapters. The client/server contract and internal policy and execution types share `nuo-protocol`. Both packages have many consumers, including code outside this repository. Reusing the existing adapter name for the client contract changes what a dependency means even when its spelling stays the same.

## Architectural Decisions

Adopt `nuo-model-adapters` as the single unified crate for vendor model codecs (`anthropic`, `google`, `openai`) and standard remote-catalog parsers (`catalog`), replacing the legacy split crates (`nuo-provider-anthropic`, `nuo-provider-google`, `nuo-provider-openai`, `nuo-provider-catalog`). Assign `nuo-wire` exclusively to Nuo's client/server Wire 48 framing, negotiation, request, response, and event transport schemas. Preserve the single adapter crate invariant from ADR-0005 and keep the plugin host/guest calling convention in `nuo-plugin-sdk::abi`.

Classify each protocol export by its producer, consumers, serialized representation and source of semantic changes. Keep wire-owned values shared when the same schema serves both endpoints. Move execution traits, pricing calculations and other domain behavior to their existing owners. Introduce a distinct transport representation only where the serialized contract and the internal model need to evolve independently. Verify that a moved type cannot introduce an upward dependency from the wire package to the engine or runtime.

Before accepting this decision, inspect downstream manifests, public re-exports, generated bindings, package-name gates and tags. If the existing adapter identity has independent released consumers, use the unambiguous fresh name `nuo-client-protocol` or provide a separately versioned migration. Preserve historical tags and their resolution. Record the selected spelling here and amend ADR-0005's naming decision when the switch lands.

## Consequences & Trade-offs

A vendor encoding change can be reviewed independently of a client compatibility change. Migration requires coordinated source updates across hosts and plugins. Existing wire fixtures, generated TypeScript and old-client interoperability provide checks on the observable boundary during the move.

## Discarded Alternatives

Renaming the entire current protocol crate would carry its mixed responsibilities into the new package. Splitting every shared value into a new crate would increase release ordering and dependency complexity without identifying an owner.
