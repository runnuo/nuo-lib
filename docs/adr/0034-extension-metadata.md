# ADR-0034 · Shared extension package metadata

Accepted 2026-12-25.

## Context

The server accepts several manifest formats. Some runtime readers supply
defaults for historical installations. This allowed incomplete packages to
pass publication checks and made descriptions unavailable for orchestration.

## Decision

Define [publisher metadata](../reference/extension-metadata.md) in
`nuo-protocol`. Project the original top-level fields into
`ExtensionMetadata` for discovery, package checks, packing and installation.
Keep kind-specific schema checks and runtime readers. Share optional fields
through `ExtensionDetails`. Existing manifest layouts and schema versions
remain in place. The server computes admission and inventory state.
Declared icons participate in the package digest.

## Consequences

Authors maintain one manifest. Clients can use the same labels and search
terms without loading extension code. A separate registry and a second
metadata file would introduce synchronization work. Existing revisions
remain readable. Repacking requires complete metadata and may change the
digest. Upgrade strict readers before distributing new fields.
