# ADR-0033 · Separate repository names from extension identity

Proposed 2026-12-25.

## Context

A bare repository name such as `web` is ambiguous in a product organization.
A component prefix such as `nuo-tool-` ties the repository URL to its
initial contribution. A tool can later ship agents and orchestration.

## Proposal

Adopt the [extension naming guide](../reference/extension-naming.md) for
new official projects. Keep repository location, manifest identity, Rust
artifact names and user-facing labels independent. Derive capabilities
from manifests. Preserve existing package IDs and call names.

## Consequences

The common extension prefix makes repositories easy to find. Browsers
need manifest metadata to filter by capability. The local tool index reads
package IDs from source manifests and rejects duplicates. Installation
still requires a package directory named after its ID. A repository
rename requires a separate review of source pins, checkout
instructions and release automation. This proposal introduces no resolver
or mandatory migration for existing repositories.
