---
id: ADR-0003
title: "Role cognition is declared, not implemented: profiles declare memory and retrieval; the host executes them"
status: accepted
date: 2026-12-04
scope: [nuo-protocol, nuo-agent, nuo-persistence, nuo-server, roles]
superseded_by: null
negative_knowledge: true
---

# 0003. Role cognition is declared, not implemented

- Status: Accepted (amended by ADR-0007: role schema v4 is closed and carries no
  executable code; tool selection lives under `[capabilities].tools`)
- Date: 2026-12-04
- Amends: —

---

## Context and Problem Statement

The role system conflated four concerns:

1. **Identity** (`prompt.md` / `instructions`).
2. **Capability** (`tools.builtin`, `admit_mcp`, `tools.wasm`).
3. **Policy** (`permissions`, `workspace_bound`).
4. **Cognition** (memory and retrieval).

The fourth had no declaration at all. Instead:

- Memory writes were a side effect of a role *listing a tool*: `execute.rs`
  recorded a turn only when `recall_memory` was installed. A role without the
  tool silently had no memory; a role with it could not turn memory off.
- Recall was a model-invoked FTS5 query with a hard-coded `"philosophist"`
  fallback. There was no automatic retrieval, no scope, and no policy.
- The context compiler's input vocabulary was closed (`ContextInputs` had no
  user prompt, `InputKey` had no turn key, `Stability` had no `Turn` band), so a
  per-turn retrieval block could not be declared at all.
- The only pre-assembly seam was a shell `UserPromptSubmit` hook that prepended
  text to the user prompt, which then became a durable transcript fact.

The result was a role model that could not express "this role remembers, and
retrieves automatically" without smuggling the behaviour through a capability
or an unrelated hook.

## Architectural Decisions

**Roles are data; cognition is host-owned.**

1. **A role declares its cognition.** `role.toml` carries `[memory]`
   (`scope`, `write`, `strategy`) and `[retrieval]` (`auto`, `producers`,
   `top_k`, `budget_tokens`, `max_latency_ms`). The schema is version 2; version
   1 is rejected.
2. **The host executes it.** `nuo-agent` reads the active role's policy. After
   prompt admission it runs the admitted turn producers (today: memory), and
   deposits their output as transient context. At round end it writes the
   exchange when `memory.write = "turn"`, regardless of which capabilities the
   role lists.
3. **Retrieval is one asynchronous stage before the pure compiler.** Producers
   run before request assembly; `ContextInputs` carries the result; the existing
   `Policy::plan` stays synchronous, pure, and total.
4. **Turn context is a distinct band.** `Stability::Turn` is never part of the
   cacheable prefix and never enters `prefix_fingerprint`. `ContextPlan` carries
   `fixed` and `transient` separately, and the witness ignores transient blocks.
   On the wire, transient blocks are a request-only message inserted before the
   current user turn — never concatenated into the instruction region.
5. **Memory is a port with an explicit scope.** `MemoryScope` is `none`,
   `session`, `project`, or `role`; the scope is encoded in the store key at the
   write, so a read cannot cross scopes by accident.
6. **WASM remains capability-only.** Prompts, profiles, memory, and orchestration
   never enter the sandbox. A capability cannot inject context or control a turn.

### Subsystem Boundaries & Structural Changes

- `nuo-protocol` owns `MemoryPolicy`, `RetrievalPolicy`, `WorkspacePosture`,
  `Stability::Turn`, and `Topic::RetrievedContext`. `AgentProfile` is the
  profile package; `ThreadRoleManifest` freezes the policies with the thread.
- `nuo-agent` owns the turn stage, the memory port consumption, and the single
  `retrieved.context` source. It owns no storage.
- `nuo-persistence` implements the memory store and the package loader.
- `nuo-server` wires the `RoleMemory` port and never special-cases a role id.

### Normative Invariants Established

- **[INV-ROLEPROF-01] A role is data**: a profile contains no executable
  orchestration beyond declared WASM capabilities.
- **[INV-MEM-01] Memory scope is explicit**: no implicit global pool; the scope
  is part of the store key.
- **[INV-MEM-02] Memory is policy-driven**: writes and automatic reads are
  decided by `[memory]`/`[retrieval]`, never by capability presence.
- **[INV-CTX-02] Turn is never cacheable**: `retrieved` blocks are emitted in
  the transient region and excluded from the prefix fingerprint.
- **[INV-RETR-01] Retrieved text is reference**: it is `Rank::Reference` (or
  `Untrusted`), never `Directive`.

## Consequences & Trade-offs

- **Positive**: A role can express persistent, automatic memory without code.
  The transcript stays the user's words; retrieval is request-only. The cacheable
  prefix is stable across turns. Adding a producer (web, workspace) does not
  change the role schema.
