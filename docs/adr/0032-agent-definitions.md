# ADR-0032 · Agent definitions and delegation relations

Accepted 2026-12-25. Updates [ADR-0031](0031-role-and-spawn-catalog.md).

## Decision

Use Agent as the public concept. The definition describes reusable
instructions, capabilities, permissions and execution defaults. An
instance is a live execution with its own identity. A delegation changes
the execution policy applied to the instance. It creates no new class of
definition. Derive the relation from the execution policy, so it cannot
drift from the runtime's depth checks.

| Previous Rust API | Current Rust API |
| --- | --- |
| AgentRoleProfile | AgentDefinition |
| RolePluginManifest | AgentDefinitionManifest |
| ResolvedRolePlugin | ResolvedAgentDefinition |
| ThreadRoleManifest | ThreadAgentSnapshot |
| MainAgentRole | AgentSelection |
| AgentKind::Subagent | AgentRelation::Delegated |
| PluginKind::Role | PluginKind::Agent |
| SpawnTemplate::from_role | SpawnTemplate::from_definition |

Keep the ACP AgentManifest for discovery of a live endpoint. A template
ID alone cannot route messages. Model message roles retain their original
semantics. The spawn catalog is an owner-controlled selection of
definitions under child-task restrictions. Installing a definition does
not insert it into that catalog.

## Compatibility

New agent packages use agent.toml with the existing v5 schema. The host
continues to accept a lone role.toml. Declaring both is ambiguous and
fails loading. The digest binds the actual filename and bytes. Renaming
a file on disk requires renewed admission when the package needs it.
The existing roles/ store, trust domains, session snapshots, message
fields and ABI 2 payloads keep their persisted spelling. The Rust API
changes require consumers to rebuild. No automatic data rewrite runs.

## Alternatives

A second AgentInstance wrapper around the runtime Agent would duplicate
identity. A new trust scope would split the existing installation into
two independent sources of authority. Neither is needed for this rename.
