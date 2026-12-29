# ADR-0041. Marketplace package ownership and reviewed installation

Accepted on 2026-12-29

## Context

Providers and tools have native admission rules. Agents have instructions,
tool requirements and an execution policy. A workflow coordinates work and
may wait for a person. Skills must remain usable by readers of SKILL.md.
An earlier catalog treated the source layout of a distribution as its public
identity. That required a workflow even for a collection of unrelated tools
and made a reusable agent look like a private member.

## Decision

Publish one signed catalog with independent package IDs. Every installable
entry has a version, publisher, file inventory, digest, host target and
declared requirements. The entry points are as follows.

| Kind | Entry point | Responsibility |
| --- | --- | --- |
| Provider | provider.toml | Describe a model endpoint and authentication options. Connection secrets stay in the host. |
| Tool | tool.toml | Own an implementation, exported operation names and required permissions. |
| Agent | agent.toml | Declare dependencies by tool package ID. Supply inline instructions or a prompt file for budgeted context assembly. |
| Workflow | plugin.toml | Orchestrate declared agents, deterministic steps and human decisions. Persist a workflow revision independently of scheduling. |
| Skill | SKILL.md | Supply portable instructions and referenced files. Install into the explicitly selected skill directory. |
| Bundle | bundle.toml | Reference one or more typed packages. Keep a receipt of the selected member digests. |

A tool may export multiple operations. Names of operations cannot satisfy a
package dependency. A bundle can be as small as one provider. References
never confer permission. Bundle nesting and executable bundle hooks are
excluded. A package owns its icon and assets. Optional signed listing artwork
is bound to a catalog digest and is disposable.

The shared protocol defines these types and the local owner commands.
The optional marketplace module in nuo-host verifies the catalog, resolves
the dependency graph, computes the review and stages files for both clients.
The server owns destination selection, admission, storage and lifecycle
operations. Agent instructions receive their own context budget. The context
engine preserves the base identity and applies the same policy to a resumed
agent.

## Installation and failure behavior

Resolve dependencies first and deduplicate by ID. Reject missing, duplicate
and mistyped references. Preview the publisher, version, operations, files,
permissions, original state and destination. Bind confirmation to the exact
catalog, reviewed items and skill plan. Verify every changed download before
the first mutation. Compare native digest and admission under the server
lifecycle lock. A workflow remains inactive until configured. An installed
provider has no account until the user connects it.

A member can be shared across bundles and independent installations.
Each member commits independently. If a later step fails, retain completed
members, show the failing step and require a new preview. Write the bundle
receipt last. Forgetting it preserves all members. A skill transaction checks
ownership and local modifications before replacement or removal. Its receipt
lives outside the portable directory.

## Consequences

Schema 3 requires new clients and a separately reviewed signed release.
The signed revision floor remains in force. Clients reject earlier catalog
schemas. Existing private runtime revisions and explicit owner operations
remain in their own lifecycle. No composite extension entry is accepted by
the marketplace. First-party and third-party packages use the same review
path. Each additional installable kind needs a manifest, verifier, lifecycle
and an explicit review surface.
