---
id: ADR-0013
title: "Package release boundaries in the shared Rust workspace"
status: accepted
date: 2026-12-08
scope: [nuo-lib, nuo-plugin-sdk]
superseded_by: null
negative_knowledge: true
---

# 0013. Package release boundaries in the shared Rust workspace

- Status: Accepted
- Date: 2026-12-08

## Context and Problem Statement

ADR-0012 moved shared implementation into one workspace. A checkout can build a consumer through relative paths even when the packaged library cannot resolve its dependencies. Third-party plugin authors need an SDK they can consume outside this checkout. Publishing a Rust type or macro also creates upgrade obligations independent of the version embedded in WASM payloads.

## Architectural Decisions

Keep members flat under `crates/` and maintain the shared workspace version for the first release. Select packages individually for crates.io. Start with `nuo-plugin-sdk` for guest authors; its `abi` module carries the shared guest/host payloads. Other members retain their existing publication settings until their consumer and dependency chain have been reviewed.

For each new entry point, document an external consumer task and identify every package Cargo must fetch, including build and target-specific dependencies. Review the public Rust types, trait signatures, re-exports and macro expansions on which consumers rely. A dependency exposed in one of these signatures becomes part of the entry point's compatibility obligations. Review WASM calling conventions and serialized payload compatibility separately from Cargo version requirements.

CI packages the SDK (including its `abi` module) and builds the archives. Before the first upload, exercise an external plugin against those artifacts on a native target and in the host's WASM sandbox. Publishing is a separate release operation.

## Consequences & Trade-offs

Host and guest changes can be reviewed atomically. The registry still needs a resolvable package for every shipped dependency. Widening the published dependency graph adds maintenance work even if the README recommends only one entry point.

## Discarded Alternatives

Publishing all workspace members would expose rapidly evolving implementation packages before a consumer needs them. A repository per package would split review of a single ABI change across the host and guest implementations. Both add coordination costs without improving the first plugin author's experience.
