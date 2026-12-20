---
id: ADR-0010
title: "Plugin changes apply by explicit reload; the Plugins scene is a reading"
status: accepted
date: 2026-12-06
scope: [nuo-protocol, nuo-server, nuo-cli, provider-plugins, tools, roles]
superseded_by: null
negative_knowledge: true
---

# 0010. Plugin changes apply by explicit reload; the Plugins scene is a reading

- Status: Accepted
- Date: 2026-12-06
- Builds on: [ADR-0007](0007-two-code-carrying-plugin-kinds-roles-are-data-mcp-is-user-config.md)

---

## Context and Problem Statement

Managing installed packages was spread over three slash commands (`/provider`,
`/tool`, `/role`), each printing prose. There was no single place to see every
package, its admission state, and whether what is on disk is what is running.

The question that came with it: should plugin changes hot-reload
automatically?

The three kinds load differently today:

| Kind | Loaded | A change on disk reaches… |
| :--- | :--- | :--- |
| Provider | process snapshot (`ProviderPluginRegistry::load`) | nothing, until `/provider reload` |
| Tool | read fresh by every mount | new threads; this thread on re-mount |
| Role | read fresh by every activation | the next activation |

And every code-carrying package that declares a capability is admitted **by
content digest** (ADR-0007). A rebuilt module has a new digest, so it is
`changed` and refused until the user approves it again.

## Architectural Decisions

1. **No automatic apply.** A file watcher never swaps plugin code into a running
   server. Providers apply on `/provider reload`; tools on re-mount (a new
   thread, `/tool approve|revoke`, or the new `/tool reload`); roles on their
   next activation.
2. **Detection, not application.** The server reports drift instead of acting on
   it: `QueryPluginInventory` compares a fresh provider scan with the loaded
   snapshot and marks a differing package `reload_pending`. Tools and roles
   need no such flag: they are read fresh, and a rebuilt package that needs
   approval already reports `changed`.
3. **`/tool reload`** re-mounts the active role's tools on this thread from
   disk. It is the step `/tool approve|revoke` already ended with, now one
   helper (`remount_active_role_tools`) with three callers. It runs between
   turns, so a model never sees its tool list change mid-turn.
4. **The Plugins scene is a reading.** A singleton workspace tab (peer of
   Settings, opened from the palette; `/plugins` is refused with that pointer,
   like `/settings`) lists every package from `QueryPluginInventory` (protocol
   44). Its three verbs — approve, revoke, reload — are the existing slash
   commands for the selected package's kind, sent through the same admission
   point as typed commands. When any plugin verb's receipt lands, whoever typed
   it, the scene re-queries.

### Normative Invariants Established

- **[INV-PLUG-04] Plugin changes apply only by an explicit act.** No watcher
  reloads a package; a provider edited, added, or removed on disk is reported
  `reload_pending` and keeps routing as loaded. Enforced by
  `plugin_inventory::tests::provider_changes_on_disk_are_reload_pending_not_applied`.
- **[INV-PLUG-05] The Plugins scene adds no verb.** Every mutation it offers is
  `/<kind> approve|revoke <id>` or `/<kind> reload`. Enforced by nuo-cli
  `actions::plugins::tests::every_verb_is_the_kinds_existing_slash_command`.

## Consequences & Trade-offs

- A plugin author iterating locally pays one keystroke (`r` in the scene) per
  rebuild. In return the running server never changes under a turn, and
  admission stays the one gate that decides what code runs.
- The inventory query hashes every provider module, so it runs on a blocking
  thread and only when asked (opening the tab, a verb receipt, `r`) — never on a
  timer.
- MCP servers are not listed: they are user configuration (ADR-0007), managed
  in `/tools` and the MCP dialog, not installed packages.

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Watch plugin directories and reload automatically (rejected)

A watcher would apply half-written packages mid-copy, swap tools while a model
is using them, and either bypass admission (unsafe) or immediately refuse the
rebuilt package anyway because its digest changed — so the "automatic" path
would mostly produce `changed` refusals. Detection keeps the useful half (you
see the drift) without the unsafe half.

### Alternative B — Give the scene its own approve/revoke requests (rejected)

Typed requests (`ApprovePlugin { kind, id }`) would duplicate the slash
handlers' admission and re-mount logic: a second path that drifts from the
first (ADR-0001's thesis). Routing the scene through the slash verbs also leaves
the same audit row in the thread's transcript either way.

### Alternative C — Watch only to push a "changed on disk" badge (deferred)

Useful but not needed: the digest already marks a rebuilt package `changed`,
and the provider comparison runs on every query. Revisit if users report
working from a stale tab.
