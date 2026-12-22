---
id: ADR-0016
title: "Native tool execution and admission"
status: accepted
date: 2026-12-10
scope: [nuo-protocol, nuo-runtime, nuo-tool, nuo-persistence, tools]
superseded_by: null
negative_knowledge: true
---

# 0016. Native tool execution and admission

## Context

The first-party filesystem, execution, web and syntax tools use native libraries or operating-system facilities. They ship as Tool Plugin packages; a role selects the packages a conversation depends on. A native subprocess inherits the operating-system privileges of the account running Nuo. The Wasm host can enforce capabilities at each host import.

## Decision

Admitting a native tool grants trust to the package manifest and the exact executable bytes for the target platform. A session owns one subprocess for each mounted native package. Its initialization reply must match the tool names declared in the manifest. Each virtual-file callback names its in-flight call, whose resolver supplies the result. Forwarding the plugin's resolved configuration requires an explicit manifest grant (`permissions.config`); see [ADR-0026](0026-plugin-owned-configuration.md).

The native stdio protocol is version 2. Native tool authors must rebuild for this protocol. The Provider Plugin WASM ABI retains version 1. Tool Plugins ship as native stdio v2 packages; the former role-private tool WASM sandbox is removed (ADR-0007), so no tool WASM ABI is hosted. Host releases execute frozen binaries to check compatibility with previously built guests.

## Consequences

Separate sessions pay a native process startup cost and can close their own processes independently. Wasm is the extension path for code that requires an enforced sandbox. Native packages suit operators who trust the author with the host account's privileges.

## Discarded alternatives

A shared native process would have to multiplex session lifetimes, credentials and virtual file resolvers through an additional isolation protocol. Running every first-party tool in Wasm would require exposing process execution and additional operating-system facilities through host imports. Those added interfaces would expand the host's authority and maintenance burden.
