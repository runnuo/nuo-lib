# ADR-0035 · Describe extensions through provides

Accepted 2026-12-25.

## Context

An extension may distribute several agents, workflows, providers and tool
packages. A single category loses this information. Duplicating permission
requests at the root also creates conflicting sources of authority.

## Decision

Use the [schema 2 distribution contract](../reference/extension-provides.md).
Group members by the loader that validates them. Keep one typed member
manifest per package and derive the permission summary from the members.
Check external dependencies against their declarations. Project standalone
packages into the same discovery model.

Stage one immutable tree and verify its digest before selecting a member.
The local owner explicitly activates members through existing installers.
A distribution never supplies an admission decision. Use the workflow
revision digest for schedules and the distribution digest for staging.

## Consequences

A failed check cannot partially install members. Explicit activation allows
independent reuse and preserves local admission decisions. Removing the
staged copy leaves activated packages under their own lifecycle. Existing
single-package formats remain valid. Unknown groups require protocol and
loader support before distribution.
