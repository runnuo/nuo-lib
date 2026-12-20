---
id: ADR-0015
title: "Provider-owned rate cards and dispatch-time accounting"
status: accepted
date: 2026-12-08
scope: [nuo-provider, nuo-agent, nuo-protocol, nuo-wire, nuo-persistence, nuo-cli, nuo-desktop]
superseded_by: null
negative_knowledge: true
---

# 0015. Provider-owned rate cards and dispatch-time accounting

- Status: Accepted
- Date: 2026-12-08

## Context and Problem Statement

Provider installation maintained a second registry of rate cards in the shared protocol crate. The provider registry and the rate-card registry could expose different snapshots during reload. Client renderers also queried that process-local registry. An external CLI process could only see prices installed inside the server. Execution accounting had a separate mismatch because the identifier used to group spend is the connection name and the card is declared under a provider ID.

## Architectural Decisions

The installed provider spec owns its rate cards. Provider reload replaces specs and their rates together. Lookup still prefers the surface's own exact and pattern matches before using a relay model's upstream namespace. Keep fixed-point calculation and the serialized rate-card value with the shared domain types.

Select the card using the connection's provider at dispatch. Keep the card and the dispatch timestamp with the attempt. Ledger settlement, the live performance view, and reported connection spend use that selection. Persisted records continue to carry their settled amounts. Concurrent spend updates accumulate in the cache, and a durable flush merges its snapshot without replacing newer cached updates.

Model picker and connection detail messages carry the effective card selected by the server. Clients render those values and their declared schedule. This adds a field to protocol 47, with updated Rust and Web schemas and a census entry covering the projection and its rate-card components.

## Consequences & Trade-offs

An in-flight request keeps the card selected at dispatch when the provider changes. New attempts see the new declaration. The picker sends rate cards for model rows that have declared prices, which increases the size of those rows. There is no extra round trip when the user opens model details.

## Discarded Alternatives

Keeping a second registry in the client would require distributing provider state separately and synchronizing its reloads. Looking up the rate again at settlement could charge an attempt at a card published after dispatch. Fetching separately when the dialog opens would require a new request and a loading state for data the server already resolves when preparing model rows.
