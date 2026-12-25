# ADR-0036 Bind extension members at activation

Accepted 2026-12-25

## Context

Two workflows may ship a reviewer. Two admitted tools may expose the same
call. A second installation must preserve the meaning of an existing plan.
A distribution may be removed while its independently installed members
remain in use.

## Decision

Use the existing typed registries. Within a group, identify a member by
extension ID, distribution digest and local ID. The host derives an opaque
runtime ID for ordinary packages. Workflows retain a logical ID and use a
digest over their linked manifest and assets. Each activation starts from a
freshly verified private copy. The host records origin separately from trust.

Resolve internal references only against the same distribution revision.
Resolve external dependencies by explicit installed package ID. An agent may
bind an exact call to an installed package and a SemVer range. Preserve the
binding in thread snapshots and check it when selecting admitted tools.
Conflicting package implementations require an explicit choice. An unmet
binding removes that capability. Model limits and authorization still apply.

The host translates workflow names at the guest boundary. Plans, grants and
accounting use runtime IDs. The guest receives logical names in receipts.
The distribution, linked workflow and executable packages have independent
digests. No install, link or draft operation approves code or starts a plan.

## Consequences

A revision can be tested alongside its predecessor. Owners retain the old
workflow, grants and plan for rollback. A distinct plan ID isolates state.
There is no implicit state migration or mutable latest pointer. Independent
external packages are shared and may change within declared compatibility
limits, subject to fresh admission. Reproducing a deployment also requires
retaining those artifacts and recording their digests.

A central registry would add an online dependency without resolving local
trust. Global short names would couple outcomes to installation order.
The contract lives in nuo-protocol, selection in nuo-tool-sdk and linking
in nuo-plugin-host. No additional service or crate is required.
