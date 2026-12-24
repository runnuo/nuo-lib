# ADR-0031 · One role model for session and task execution

Accepted 2026-12-24

## Decision

`AgentRoleProfile` describes a role. A plugin and its persisted thread snapshot
use the same hydration rules for identity, tools and permissions.
`SpawnTemplate` combines a role with the restrictions of a child task.
`SpawnCatalog` grants exact templates in stable name order. It starts empty.
The runtime owns live instances. The server's peer directory lists existing
endpoints. No catalog entry implies a running agent or a communication link.

Built-in presets remain static data. The public set excludes internal titling.
Hosts can narrow the set, add admitted plugin roles and reject duplicate or
reserved IDs. Plugin tasks receive only the intersection with canonical
read-only tools. The SDK checks both the canonical tool name and runtime
properties. A tool alias cannot manufacture a grant.

## Consequences

Remove the parallel generic protocol Agent, the subordinate role enum and
the static delegation table. Migrate to the runtime Agent, role profile and
host catalog. This is a Rust API break. It requires no new wire operation,
thread schema or Role Plugin schema. A second plugin format for templates
would duplicate identity and permission parsing. Reconsider one only if
multiple independently versioned execution policies for a single role are
required.

The protocol contains data and deterministic selection rules. Provider
calls, plugin file access, admission, process lifetime and network policy
remain with their existing owners.
