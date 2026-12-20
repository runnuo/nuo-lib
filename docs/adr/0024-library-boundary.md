---
id: ADR-0024
title: "Contracts, SDKs and host primitives"
status: accepted
date: 2026-12-20
scope: [nuo-lib]
---

# 0024. Contracts, SDKs and host primitives

The workspace contains `nuo-protocol`, `nuo-host`, `nuo-tool-sdk`, `nuo-tool-macros`, `nuo-provider-sdk` and `nuo-model-wire`. A contract has one definition. The Provider trait belongs to the protocol. Vendor codecs and HTTP streaming share a single optional dependency for consumers. `nuo-model-wire` implements the protocol through injected credentials and transport options. It has no host, registry or persistence dependency. Execution loops, persistence, application clients and deployment policy evolve outside this workspace.

Sharing a mechanism does not require a shared policy. Host primitives may implement discovery or transport mechanics without choosing credentials, trust decisions or session lifetimes. Adding a new consumer must not introduce an application dependency into any library. This supersedes the membership rules in ADR-0012 and ADR-0020.

Plugin admission follows the declared permissions, transport and module. Fixture provenance is absent from the shared types. Test packages live with their consumers. This supersedes the fixture placement in ADR-0001, ADR-0004 and ADR-0005.

Run `python3 scripts/check_architecture.py` from this workspace to check its dependencies.
