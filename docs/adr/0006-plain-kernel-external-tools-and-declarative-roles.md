---
id: ADR-0006
title: "Plain kernel, external Tool Plugins, and declarative Role Plugins"
status: accepted
date: 2026-12-05
scope: [nuo-protocol, nuo-tool, nuo-persistence, nuo-agent, nuo-runtime, nuo-plugin-host, nuo-cli, tools, roles]
superseded_by: null
negative_knowledge: true
---

# 0006. Plain kernel, external Tool Plugins, and declarative Role Plugins

- Status: Accepted (updated 2026-12-17 to match the final role/tool implementation)
- Date: 2026-12-05
- Amends: ADR-0003, ADR-0004, ADR-0005

## Decision

1. **The kernel carries only orchestration-native meta-tools.**
   `nuo-agent` owns cognitive tools (`ask_user`, `todo`, `recall_memory`,
   `tool_search`); filesystem, shell, web and code-query each ship
   from an independent Tool Plugin repository. The engine does not link
   concrete capability crates.
2. **Tool Plugins use one manifest and the native stdio v2 runtime.**
   `tool.toml` (`schema_version = 1`) declares names, runtime, permissions, and
   entrypoint; the embedded `descriptors.json` declares policy and presentation
   metadata. `runtime = "stdio"` runs the native `nuo-tool-host-v2` protocol.
   Installation, digesting, and Admission are owned by the server control plane
   (`nuo-server plugin ...`), with the shared trust ledger in `nuo-persistence`.
3. **Roles are declarative packages.**
   A Role Plugin (`role.toml` schema v4, closed) declares identity/instructions,
   workspace posture, Tool Plugin dependencies, tool capability patterns,
   permissions, and optional declared memory/retrieval/entry metadata. A role
   carries no executable code and no MCP configuration. Clients render roles
   from server projections; they do not parse or hardcode role packages.
4. **Built-in developer profile is a policy fallback, not a privileged role
   implementation.**
   `MainAgentRole::Developer` / `AgentRoleProfile::developer()` define the
   default developer tool policy when no role plugin overrides it. Domain roles
   (`developer`, `operator`, `philosophist`) are also installable declarative
   packages with independent repositories.

## Boundaries

- `nuo-protocol`: role/tool manifests, wire vocabulary, `ThreadRoleManifest`.
- `nuo-persistence` + `nuo-plugin-host`: role/tool package loading, digest,
  Admission, registry, and effective tool mounting.
- `roles` / `tools` repositories: declarative role and tool package sources;
  they only build/stage their own artifacts.
- Clients: receive role declarations/projections over Wire and render them.

## Consequences

- Tool and role capability additions do not require recompiling the server.
- Package changes fail closed on digest mismatch until re-approved.
- Roles remain pure data; tool implementations live only in Tool Plugins, and
  provider hook logic lives only in Provider Plugins.
