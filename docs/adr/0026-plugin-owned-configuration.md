---
id: ADR-0026
title: "Plugin-owned configuration: schema-driven settings, platform-owned storage"
status: accepted
date: 2026-12-27
scope: [nuo-protocol, nuo-tool-sdk, nuo-plugin-host, nuo-persistence, nuo-server, nuo-cli, tools]
superseded_by: null
negative_knowledge: true
---

# 0026. Plugin-owned configuration: schema-driven settings, platform-owned storage

- Status: Accepted
- Date: 2026-12-27
- Amends: [ADR-0001](0001-provider-semantics-live-in-provider-plugins.md), [ADR-0006](0006-plain-kernel-external-tools-and-declarative-roles.md), [ADR-0016](0016-native-tool-execution-and-admission.md)
- Builds on: [ADR-0010](0010-plugin-changes-apply-by-explicit-reload-and-the-plugins-scene-is-a-reading.md), [ADR-0020](0020-public-surface-and-protocol-tool-inversion.md)

---

## Context and Problem Statement

The `web` Tool Plugin supports nine search backends and three page-reading
backends. Every one of them was described by the **platform**, not by the
plugin:

- `nuo-protocol` carried a closed `WebSearchProvider` / `WebReaderProvider`
  enum, the vendors' default endpoints, their display names, credential
  requirements and environment-variable names (`web_config.rs`).
- `nuo-server` carried `resolve_web_config` (vendor env lookup),
  `handlers_websearch` (a web-shaped settings handler), a `WebCredentials`
  table keyed by *compiled* provider id, and a `web_config` permission branch
  that forwarded a web-shaped blob into the plugin process.
- `nuo-tool-sdk` carried web-shaped readiness and timeout rules
  (`ToolAvailabilityRule::{WebSearch, WebReader}`, `ToolTimeoutRule::WebRequest`).
- `nuo-cli` carried two hardcoded settings categories (`Web Search`,
  `Web Reader`), a web-shaped dropdown builder and a `web_credential:` editor
  target.

Three defects followed directly:

1. **Adding or retiring a vendor required changing the protocol layer** — the
   zero-dependency root every frontend compiles against — plus the server's
   credential table, plus the client's settings categories. That inverts
   ADR-0001 (vendor semantics live in plugins) and ADR-0006 (the kernel carries
   no concrete capability), and it means a third-party tool plugin can never
   expose a setting at all.
2. **Behaviour no single plugin could express**: "several search providers with
   a fallback order" has no place to live when the platform defines a single
   scalar per axis.
3. **The next configurable tool would clone the whole stack**: `shell`,
   `filesystem` and `code-query` each have policy worth configuring, and each
   would have needed its own enum, view, update request, handler, credential
   table, client category and dropdown.

## Architectural Decisions

1. **The plugin declares its configuration; the platform provides the
   mechanism.** A tool package declares a `[config]` table in `tool.toml`:
   - `[[config.groups]]` — the settings pages it exposes (`id`, `title`,
     `description`);
   - `[[config.fields]]` — one entry per setting: `id` (dotted, stable),
     `group`, `label`, `description`, `kind` (`text | number | bool | enum |
     secret`), `default`, enum `options`, `min`/`max`/`step`/`unit`, `env`
     (for a secret), `when` (visibility guard on another field) and `required`
     (readiness).
   The schema is validated at package admission (`lifecycle::inspect`): a
   half-valid schema is refused at install rather than surfacing later as a
   broken settings page.
2. **The platform stores, validates, redacts and hot-applies — nothing more.**
   - Non-secret values live in `agent.toml` under `[plugins.<id>]`, flat and
     keyed by field id (`"search.provider" = "exa"`), so one plugin's table is
     a lossless image of what its schema declares.
   - Secrets live in `credentials.toml` under `[plugins.<id>]`, keyed by secret
     field id; a secret field may name an environment variable consulted first.
     A secret is never written to `agent.toml`, never echoed over the wire, and
     reported to clients only as `environment | stored | missing`.
   - One revisioned control request applies non-secret values and secrets
     together: `UpdatePluginConfig { plugin_id, expected_revision, values,
     secrets }`. `values` uses `null` to clear a stored override; an empty
     secret clears the stored secret. Revisions are **per plugin**, so editing
     one plugin cannot invalidate another's compare-and-swap.
   - `QueryPluginConfig` returns one `PluginConfigView` per installed plugin
     that declares a schema: schema, effective values (defaults applied), and
     secret states.
3. **Readiness and budgets are declared, not coded per plugin.** A descriptor
   may declare `availability: { config_ready: { group } }` — the tool is
   available when every required, currently visible field of that group holds a
   usable value — and `timeout_rule: { kind: "config_timeout", field, grace_ms }`
   — the call budget is a bounded `number` field (seconds) plus a grace. Both
   are evaluated by the host from the manifest schema and the live resolved
   configuration; a package that declares a rule it cannot satisfy fails
   closed.
4. **The resolved map reaches the plugin process unchanged.** When the manifest
   grants the `config` permission, the host forwards the plugin's own resolved
   `field id -> value` object (secrets included) in the call metadata
   (`ToolInvocationMeta::plugin_config`). A plugin rebuilt per call from that
   map needs no in-plugin cache, so there is nothing to invalidate.
5. **Clients render the schema; they never name a plugin or a vendor.** The
   settings view derives its left-nav pages from the snapshot: client-owned
   pages (appearance, components), one page per declared group, then system. A
   page's rows are its currently visible fields; the control for each row is
   chosen by the declared kind. `nuo settings <name>` resolves a page name once
   the snapshot arrives, because the page order depends on which plugins are
   installed.

### Normative Invariants Established

- **[INV-PLUGINCFG-01] The platform names no vendor.** `nuo-protocol`,
  `nuo-tool-sdk`, `nuo-plugin-host`, `nuo-server` and `nuo-cli` contain no tool
  or vendor identifier from any tool plugin's domain; the web vendor catalog,
  its endpoints, display names and environment variables live in `extensions/nuo-ext-web`.
- **[INV-PLUGINCFG-02] Secrets never travel on the value channel.** A secret
  field is rejected on `values`, a non-secret field is rejected on `secrets`,
  `agent.toml` never stores a secret, and a view carries only
  `PluginSecretState`.
- **[INV-PLUGINCFG-03] A plugin's configuration table is written under the
  ownership-based reconciliation**: only the plugin table being mutated is taken
  from memory; every other table comes from disk, so a concurrent hand edit is
  never clobbered.
- **[INV-PLUGINCFG-04] Readiness is derived, never restated.** Tool
  availability and call budgets come from the declared schema and live
  configuration; no plugin's readiness rule is duplicated in the host.

## Consequences & Trade-offs

- **Positive**:
  - Adding, retiring or reordering a backend is a change to `extensions/nuo-ext-web` alone:
    one module, one factory arm, one option, one secret field.
  - Any Tool Plugin can expose settings, secrets and readiness with no protocol
    or client change; the settings UI is generated, not written.
  - Multi-backend behaviour (fallback chains, ordering, per-vendor keys that
    survive a switch) has somewhere to live — inside the plugin.
  - `nuo-protocol` shrank: a whole domain module (`web_config.rs`) left the
    bottom layer.
- **Negative / costs**:
  - A schema in `tool.toml` is more verbose for the plugin author than a
    platform-side enum was.
  - The platform must trust the schema it admitted: `required`, `when` and
    `env` are the plugin's own claims. Admission already grants the plugin the
    host account's privileges (ADR-0016); a wrong `required` only misreports
    readiness, it grants no authority.
  - There is no per-role or per-thread override yet: `[plugins.<id>]` is
    instance-wide. The resolver is the single place a layered policy would
    attach.
- **Discarded alternatives**:
  - **Keep the web enum but let the plugin own the endpoints.** Only moves the
    constants; the platform still enumerates vendors and the client still
    hardcodes pages.
  - **Let the plugin manage its own file and UI.** Secret file permissions and
    redaction would be re-implemented per plugin with no guarantee, and a
    plugin-owned UI contradicts ADR-0020 (`nuo-cli` and `nuo-view` never depend
    on `nuo-tool-sdk`).
  - **Store configuration in the plugin's own directory.** Externally edited
    secrets, no unified revision/compare-and-swap, and no way for a settings
    client to render a plugin it has not started.
