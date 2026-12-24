---
id: ADR-0030
title: "Server and client plugin ownership"
status: accepted
date: 2026-12-24
scope: [nuo-lib, nuo-agent, nuo-server, nuo-cli, nuo-desktop, roles, tools]
---

# 0030. Server and client plugin ownership

This decision supersedes the role presentation fields in [ADR-0007](0007-two-code-carrying-plugin-kinds-roles-are-data-mcp-is-user-config.md) and the CLI presenter exception in [ADR-0028](0028-bounded-ui-view-contract-and-conformance.md). It preserves the no-client-code rule in [ADR-0021](0021-declarative-plugin-ui-view-protocol.md).

## Boundary

Classify a capability by the component that exercises authority. Desktop can embed an execution runtime or attach to a remote server. Its UI extensions have the same limited authority in either mode.

| Owner | Inputs and decisions | Lifetime |
| --- | --- | --- |
| Server plugin host | Provider, Role and Tool packages, installation, trust, credentials and reload | Server installation |
| Execution runtime | Role capabilities, permission checks, tool calls, results and model observations | Session and turn |
| Shared contract | Optional ToolDisplaySpec hints, bounded UiView, inert UiIntent and fallback text | Snapshot and transcript |
| CLI | Terminal glyphs, landing art, keyboard dispatch, selection, disclosure and themes | Local TUI process |
| Desktop | Native layouts, widget state and local intent handling | Local Desktop process |

Tool execution must work without either UI. A role can select a tool without depending on an extension in any client. Server approval grants no client privileges. Server inventory, configuration and control messages accept only server plugin kinds. A client never fetches a package in response to a tool result. A client installation never changes role admission.

## Data and behavior

1. The executable returns one semantic result. Keep the model observation independent of the human view. Include a usable plain-text fallback for any custom view. Code pagination hints stay in the model observation.
2. A thread snapshot may supply declarative pending-call labels and hints. Resolve them within that thread. Do not use tool names, aliases or opaque node IDs as renderer keys. A finished view carries its own summary and disclosure hint. A local explicit choice wins over the hint.
3. The renderer validates the view before traversal. Unsupported schema versions, unknown nodes and out-of-bounds trees fall back to bounded text. A missing optional extension selects the built-in renderer. Widgets and interaction state stay local. Neither syntax highlighting nor diff numbering may read files named by a result.
4. Wire 50 keeps the former TUI layout and color message tags reserved for decoding. New clients never send them, the server rejects those requests, and clients ignore stale acknowledgements. No client plugin registry or settings are synchronized.
5. Role packages use closed schema 5. Remove the entire former entry table, including TUI assets. Only identity, prompt, dependency, capability, permission, workspace and cognition data belong in the manifest. Upgrade instructions are in the server role guide. Historical thread manifests retain their existing format.

## Client packages

Each host reads its own configuration directory's `plugins/<id>.json` at interactive startup. Version 1 is declarative. Required fields are `schema_version = 1`, `host` (cli or desktop) and `id` (filename stem matching `[a-z][a-z0-9-]{0,63}`). Optional `enabled` defaults to true. The host defines the typed options inside `renderers` and `behavior`. The clients can evolve their vocabularies independently.

Only regular files up to 64 KiB are eligible. Symlinked plugin directories and manifests are rejected. On Unix manifests must be owned by the effective user and deny group and other writes. Discovery ignores project directories. Invalid manifests produce a local diagnostic. In filename order, a valid enabled package claims all its slots atomically. Conflicts reject the later package. Removing or disabling a package and restarting restores the underlying behavior. Client settings are never rewritten with values contributed by a package.

## Optional tool recommendations

A role declares required server packages. A Tool package may recommend one local extension per host for an individual exported tool. The following entry in the Web package applies to search alone.

```toml
[ui.search_web]
contract = "web.search@1"

[ui.search_web.extensions]
cli = "web-cli"
desktop = "web-desktop"
```

The server checks tool names against `provides.tools`, validates the contract and IDs, and binds recommendations from the admitted manifest to the tool display catalog. Stdio initialization cannot redirect these recommendations. Aliases carry the same hint. Settings resolve the current thread's hints against local files and deduplicate them. An ID never supplies a download location, a command, or an installation grant.

A result selects a renderer by its own `UiView.contract`. The snapshot only assists discovery. This keeps historical rendering independent of today's installed tools. A custom view may claim the contract declared for its tool. The existing typed WebSearch result has a stable projection to a list with the `web.search@1` contract. The model observation, original result and fallback stay intact. A breaking shape change needs a fresh contract version and a preserved decoder for existing results.

A contract uses dotted lowercase identifiers and a positive decimal major version. Clients match the entire string and check the view schema, bounds and shape. The link renderers require a nonempty root list of unchecked links with HTTP or HTTPS intents and a successful result. A missing binding, disabled renderer, duplicate claim, incompatible API or shape mismatch leaves generic view rendering in place. Invalid generic views still degrade to bounded fallback text.

### Local lifecycle

Tool companions are single JSON files under each client's configuration directory in `extensions/<id>.json`. Standalone customizations under `plugins/` remain independent. A companion declares `schema_version`, `id`, `host`, `host_api`, a positive integer package `version`, `contract` and `renderer`. Each client declares its own native renderer and API. The shared loader validates files and enforces exclusive binding per contract. Changes use a registry lock and atomic file replacement. The client takes a startup snapshot.

Use `nuo extension` or `nuo-desktop extension` with `list`, `install FILE`, `upgrade FILE`, `enable ID`, `disable ID` or `uninstall ID`. Installation takes an explicit local file. Upgrade requires a higher package version and preserves the user's disabled state. A tool distribution may ship companion files as separate artifacts alongside the server package. The server package contains only the manifest and executable.

## Alternatives evaluated

| Option | Decision and reason |
| --- | --- |
| Mandatory CLI and Desktop packages for every server tool | Reject. It multiplies release dependencies and makes independent clients and historical transcripts dependent on installed tools. |
| Require both clients to implement identical widgets | Reject. A terminal can stack pages while Desktop retains a selected tab. The same content, failure state and fallback must remain accessible. |
| Separate native renderer choices and local behavior | Adopt. Exhaustive semantic node matching and typed host registries keep implementation details local and avoid dynamic dispatch infrastructure. |
| Portable executable UI, a new ABI or a WASM host | Defer. The concrete requirements need no guest code. A future proposal must identify a capability unavailable declaratively and define local grants, isolation, resource limits, versioning and removal. |
| Opaque per-domain data on Wire | Defer. No current producer needs it. Require a real producer and a standard view fallback before extending the shared schema. |
| Combined server and client plugin management and trust store | Reject. Remote server administration and local presentation involve different machines and different decisions. |

## Verification

Run the protocol and UI view tests, server role admission and packaging tests, and both clients' renderer and plugin tests. The same semantic result must work live and after restoration with the extension enabled, absent or malformed. Test unknown schema versions independently from unknown node types. Check local shortcut conflicts and theme saves with an empty outbound queue, and native Desktop layouts at narrow and wide widths.
