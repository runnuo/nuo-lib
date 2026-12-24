---
id: ADR-0007
title: "Two plugin kinds carry code, a role is data, and MCP is the user's configuration"
status: accepted
date: 2026-12-06
scope: [nuo-protocol, nuo-agent, nuo-persistence, nuo-plugin-host, nuo-server, roles, tools]
superseded_by: null
negative_knowledge: true
---

# 0007. Two plugin kinds carry code, a role is data, and MCP is the user's configuration

- Status: Accepted
- [ADR-0030](0030-server-and-client-plugins.md) replaces schema 4 with schema 5 and moves presentation to client plugins.
- Date: 2026-12-06
- Amends: [ADR-0003](0003-role-cognition-is-declared-not-implemented.md)
  (`[INV-ROLEPROF-01]`: a role no longer carries WASM capabilities),
  [ADR-0006](0006-plain-kernel-external-tools-and-declarative-roles.md)
  (§2 role-private `tools/*.wasm`, §3 `admit_mcp` and bundled `[mcp.*]`)

---

## Context and Problem Statement

After ADR-0006 there were three ways to put code behind a tool name and two ways
to put an MCP server in front of the model:

1. **Tool Plugins** (`tool.toml`, native stdio v2): shared packages, the path
   ADR-0006 made primary.
2. **Role-private WASM** (`role.toml` `[[capabilities.wasm]]`, `tools/*.wasm`):
   a second tool adapter, a second permission model, and a second sandbox path
   that could not be shared and was not exercised by any shipped role.
3. **Role-bundled MCP** (`role.toml` `[mcp.<name>]`): a server spawned under
   the role's `[permissions]`, layered into the MCP runtime beside the user's
   own.

And a role filtered the user's MCP servers with `admit_mcp` patterns.

No shipped role used (2) or (3). Each kept a second copy of a mechanism alive:
`RolePermissions` carried `allow_domains`/`fs_read`/`fs_write`/`env_vars` that
only role WASM read; `McpServerConfig` carried role-only sandbox flags; the role
loader hashed and compiled modules. A role was described as "data" while its
manifest could carry executables.

## Architectural Decisions

**A role carries no code. Code enters the host through exactly two plugin kinds:
Provider Plugins (WASM hooks) and Tool Plugins (native stdio v2). MCP servers
are the user's configuration.**

| Kind | Carries | Runtime | Selected by |
| :--- | :--- | :--- | :--- |
| Provider Plugin | how to speak to one vendor surface | WASM hooks (`nuo_provider_abi_v1`) | a connection |
| Tool Plugin | tools the model can call | native stdio v2 (`nuo-tool-host-v2`) | a role's `[dependencies]` + `[capabilities]` |
| Role | identity, tool selection, posture, declared cognition/presentation | none | the user |
| User configuration | connections, MCP servers, default role | none | the user |

### Subsystem Boundaries & Structural Changes

- **`role.toml` v4** (`ROLE_PLUGIN_SCHEMA_VERSION = 4`) is closed with
  `deny_unknown_fields` and models every shipped field explicitly:
  `schema_version`, identity/prompt, `workspace = "bound" | "unbound"`,
  `[dependencies].tools`, `[capabilities].tools`, `[permissions]` (`confined`,
  `deny`), optional `[memory]` / `[retrieval]`, and optional `[entry]` /
  `[entry.tui]`. `[[capabilities.wasm]]`, `[mcp.<name>]`, and
  `capabilities.admit_mcp` are parse errors. v1–v3 are rejected; there is no
  dual-read path. The three shipped roles are v4.
- **Admission** of a role is required only for `confined = false`, the one
  elevation a role can still request.
- **Wasm tools** exist only in Provider Plugins; the legacy role-private WASM
  tool sandbox (`WasmToolAdapter`, `CompiledWasmTool`, `load_plugin_tools`,
  `ROLE_PLUGIN_TOOL_SOURCE`, `WasmToolSpec`) and the engine's third
  role-plugin tool bucket are deleted. Tool Plugins are executed through
  `nuo-plugin-host::tool` from their `Initialize` descriptors; the runtime links
  no concrete tool crate.
- **MCP**: roles carry no MCP configuration. `AgentRoleProfile.admit_mcp`
  remains a crate-level capability filter for non-role callers (default `*`);
  roles never narrow the user's servers, and a role blocks a specific tool by
  name through `[permissions].deny`. The MCP runtime keeps no role layer.

### Normative Invariants Established

- **[INV-ROLEPROF-01] (revises ADR-0003) A role is data**: a role contains no
  executable code — no WASM module, no MCP server, no host-capability grant.
  Enforced by the closed schema and
  `role_plugin::tests::a_role_cannot_carry_code_or_mcp_servers` and
  `roles::tests::shipped_roles_are_valid_v4_packages`.
- **[INV-PLUG-01] Code enters through two kinds**: a tool is executed only from
  a Tool Plugin or the engine's cognitive primitives, and provider semantics
  only from a Provider Plugin. Enforced by descriptor validation in
  `nuo-tool` (`plugin-runtime` feature) and `nuo-plugin-host::lifecycle::tests::*`.
- **[INV-PLUG-02] MCP servers are user configuration**: a role can neither add,
  nor select, nor remove an MCP server; the role schema has no MCP table and a
  role may only deny a tool by name.
- **[INV-PLUG-03] A role's only elevation is its posture**: role Admission is
  required iff `confined = false`. Enforced by
  `role_plugin::tests::a_data_only_profile_validates_and_needs_no_admission_while_confined`
  and `roles::tests::admission_fails_closed_on_pending_changed_denied_and_expired`.

## Consequences & Trade-offs

- **Positive**: one way to ship a tool, one way to ship a provider surface, one
  place MCP is configured. Roles become reviewable as text. Dead permission
  fields, a dead MCP layer, a dead tool sandbox, and four dead MCP flags are
  gone rather than documented.
- **Negative & Incurred Costs**:
  - A domain-specific tool that used to ride inside its role is now its own
    Tool Plugin package plus one `[dependencies]` line. No shipped role had one.
  - A role can no longer *narrow* the user's MCP set by pattern; it denies tools
    by name. The user, not the role, owns which servers run.
  - `role.toml` v1–v3 packages must be migrated by hand; the error names the
    schema version.

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Keep role-private WASM as a convenience (rejected)

- **Why considered**: a role with one bespoke tool ships as one directory.
- **Why rejected**: it is a Tool Plugin with a worse name: same adapter, same
  sandbox, but unshareable, admitted under the role's digest, and carrying a
  second permission model on `RolePermissions`.

### Alternative B — Make a packaged MCP server a Tool Plugin runtime (`runtime = "mcp"`) (rejected)

- **Why considered**: it would give a shipped MCP integration digest Admission
  and package-scoped permissions.
- **Why rejected**: MCP servers are already user configuration with their own
  trust path (`/mcp`, project trust for `.nuo/` servers). A third runtime would
  duplicate that path for no shipped consumer.

### Alternative C — Run MCP in the client (`nuo-cli`, later `nuo-desktop`) (rejected)

- **Why considered**: MCP servers are a user's personal integrations, which read
  as client concerns.
- **Why rejected**: the MCP client is whoever runs the agent loop. Moving it
  would route every tool call through a frontend, implement MCP twice, and leave
  a thread with no frontend attached without its tools.

### Alternative D — Keep `admit_mcp` patterns on roles (rejected)

- **Why considered**: a narrowly-scoped role (`philosophist`) could hide
  unrelated servers.
- **Why rejected**: the user mounted those servers; a role overriding that is the
  role owning user configuration. Name-level `deny` covers the real need.
