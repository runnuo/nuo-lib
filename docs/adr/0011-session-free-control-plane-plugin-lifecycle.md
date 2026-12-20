---
id: ADR-0011
title: "Plugin lifecycle lives on the session-free control plane with one server service"
status: accepted
date: 2026-12-07
scope: [nuo-protocol, nuo-persistence, nuo-server, nuo-cli, provider-plugins, tools, roles]
superseded_by: null
negative_knowledge: true
---

# 0011. Plugin lifecycle lives on the session-free control plane with one server service

- Status: Accepted
- Date: 2026-12-07
- Builds on: [ADR-0007](0007-two-code-carrying-plugin-kinds-roles-are-data-mcp-is-user-config.md), [ADR-0010](0010-plugin-changes-apply-by-explicit-reload-and-the-plugins-scene-is-a-reading.md)
- Partially supersedes: [ADR-0010](0010-plugin-changes-apply-by-explicit-reload-and-the-plugins-scene-is-a-reading.md) (`[INV-PLUG-05]` and its Alternative B; `[INV-PLUG-04]` remains unchanged)

---

## Context and Problem Statement

ADR-0010 established two principles:
1. `[INV-PLUG-04]` — Plugin changes apply only by an explicit act (never by a file watcher).
2. `[INV-PLUG-05]` — The Plugins tab was a thin reading that routed `approve`, `revoke`, and `reload` through thread-scoped slash commands (`/provider`, `/tool`, `/role`).

In practice, coupling plugin management to thread-scoped `AgentRequest::SlashCommand` and `AgentRequest::QueryPluginInventory` created three structural problems:

1. **Wrong scope**: Installed Provider, Tool, and Role packages are host-global server resources, not thread state. Opening the Plugins tab with zero active threads failed to query or mutate plugins (`"No thread is attached to carry the request"`).
2. **Incomplete lifecycle**: Users could approve, revoke, or reload packages, but could not install or uninstall packages cleanly through the server (with dependency checks, atomic staging, trust-ledger cleanup, and provider snapshot unload).
3. **No non-interactive operational CLI**: Automation and daily terminal workflows had no `nuo plugin <list|install|uninstall|approve|revoke|reload>` command speaking to the running server, while `nuo-server plugin` remained focused on plugin authoring (`init`, `check`, `test`, `pack`).

At the same time, ADR-0010's concern about duplicating admission/reload logic across two code paths was valid — the real fix is a **single server-side domain service**, not forcing structured host management through thread-scoped text commands.

## Architectural Decisions

1. **One library-side domain service (`nuo_plugin_host::lifecycle`) is the SSOT.**
   `approve_plugin`, `revoke_plugin`, `reload_plugins`, `install_plugin`, and `uninstall_plugin` live in `nuo-lib/crates/nuo-plugin-host`; the runtime control-plane handler and the in-thread slash commands (`/provider`, `/tool`, `/role`) delegate to it, and slash commands only append their thread-local post-steps (e.g., `remount_active_role_tools`).
2. **Session-free control-plane wire RPCs (Protocol 46, clean break).**
   `AgentRequest::QueryPluginInventory` and `AgentResponse::PluginInventory` are retired. All plugin operations move onto `ControlRequest`:
   - `ControlRequest::QueryPluginInventory` → JSON `PluginInventory` (including `dependents` on Tool entries).
   - `ControlRequest::ApprovePlugin { kind, id }` → JSON `PluginActionReport { summary, inventory }`.
   - `ControlRequest::RevokePlugin { kind, id }` → JSON `PluginActionReport { summary, inventory }`.
   - `ControlRequest::ReloadPlugins { kind }` → JSON `PluginActionReport { summary, inventory }`.
   - `ControlRequest::InstallPlugin { source, force }` → JSON `PluginActionReport`.
   - `ControlRequest::UninstallPlugin { kind, id, force }` → JSON `PluginActionReport`.
   Returning `PluginActionReport { summary, inventory }` updates the caller atomically in one round-trip.
3. **Safe, atomic package lifecycle.**
   - `install_plugin` validates the source directory with the canonical package loader (`provider.toml`, `tool.toml`, or `role.toml`) before copying, rejects symlinks escaping the source root, refuses overwriting unless `force` is set, stages into a sibling directory, and swaps atomically.
   - `uninstall_plugin` validates strict kebab-case IDs, checks reverse dependencies (refusing Tool uninstall with `plugin_in_use` when installed Roles depend on it unless `force` is set), removes the package directory without following symlinks outside, deletes its trust grant row in `workspace_trust_grants`, and reloads the provider snapshot when uninstalling a Provider.
4. **Clear client separation of concerns.**
   - **TUI Plugins tab**: Stays discoverable via `Alt-k → Plugins` (no default global shortcut; user-remappable via `[keybindings] plugins = "..."`). Operates over the session-free control plane (works with zero threads) and adds confirmed uninstall (`d` / `Delete` → inline confirmation warning of any dependent roles → `y` to confirm / `Esc` to cancel).
   - **Non-interactive CLI (`nuo-server plugin ...`)**: Primary operational interface for `list`, `install <dir> [--force]`, `uninstall <kind> <id> [--force]`, `approve`, `revoke`, and `reload` (all supporting `--json`).
   - **`nuo-server plugin`**: Remains dedicated to plugin authoring (`init`, `check`, `test`, `pack`).

### Normative Invariants Established

- **[INV-PLUG-04] (retained from ADR-0010)** Plugin changes apply only by an explicit act; no file watcher swaps code automatically.
- **[INV-PLUG-06] Plugin lifecycle is session-free and single-sourced.** Every plugin query and mutation travels over `ControlRequest` (requiring no attached thread) and executes through `nuo_plugin_host::lifecycle`; slash commands delegate to the same service.
- **[INV-PLUG-07] Uninstall is dependency-aware and cleans trust state.** Uninstalling a package removes its managed directory, deletes its trust-ledger row, reloads provider snapshots when applicable, and refuses removing a Tool required by an installed Role unless explicitly forced.

## Consequences & Trade-offs

- **Positive**: TUI Plugins tab works with zero open threads; CLI, TUI, and future Web UI share one typed control-plane API; uninstall leaves no orphaned trust grants or stale loaded provider snapshots; zero logic duplication between slash commands and control-plane RPCs.
- **Trade-off**: Protocol version bumps to 46 (clean break; `AgentRequest::QueryPluginInventory` and `AgentResponse::PluginInventory` are removed).

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Keep routing Plugins tab mutations through `AgentRequest::SlashCommand` (rejected)
Forces host-global package management through a thread duplex, breaks with zero threads open, and cannot cleanly express structured `install` / `uninstall` results or machine-readable error codes (`plugin_in_use`, `plugin_already_installed`).

### Alternative B — Assign a default global keyboard shortcut (e.g. `Alt-p`) to open the Plugins tab (rejected)
Global `Alt-*` chords are scarce in terminal environments and reserved for high-frequency navigation (`Alt-k`, `Alt-t`, `Alt-w`, `Alt-0`, `Alt-1..9`, `Alt-,`, `Alt-s`). Plugin management is a low-frequency operational surface; `Alt-k → Plugins` plus optional `[keybindings]` remapping satisfies both discoverability and power-user ergonomics without chord bloat.
