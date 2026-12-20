---
id: ADR-0009
title: "Sandbox budgets scale with the call's input and are calibrated by measurement"
status: accepted
date: 2026-12-06
scope: [nuo-protocol, nuo-plugin-host, provider-plugins, tools]
superseded_by: null
negative_knowledge: true
---

# 0009. Sandbox budgets scale with the call's input and are calibrated by measurement

- Status: Accepted
- Date: 2026-12-06
- Amends: [ADR-0001](0001-provider-semantics-live-in-provider-plugins.md)
  ("Fuel and timeout budgets … must be set from measurement")

---

## Context and Problem Statement

ADR-0001 accepted that every provider request runs in `wasmi`, an interpreter,
with JSON in and out, and left two items open: budgets "inherited from the
role-plugin defaults … must be set from measurement", and possible mitigations
(a byte-level frame fast path, pass-through declarations, one instance per
stream).

`crates/nuo-plugin-host` provider sandbox benchmarks measures the shipped modules
(release build, default budgets):

| Hook | Input | Fuel | Peak memory | Time |
| :--- | ---: | ---: | ---: | ---: |
| Antigravity `transform_event` | 94 B | 0.45 M | 1.1 MiB | ~60 µs |
| Qoder `transform_event` | 94 B | 0.41 M | 1.1 MiB | ~43 µs |
| Antigravity `reshape_body` | 100 B | 0.76 M | 1.1 MiB | ~0.17 ms |
| Antigravity `reshape_body` | 800 KiB | 77.7 M | 4.2 MiB | ~14 ms |
| Antigravity `parse_response` | 1 MiB | 71.8 M | 8.1 MiB | ~12 ms |
| Antigravity `parse_response` | 3 MiB | 214.7 M | 21.2 MiB | ~38 ms |

The default budget was a flat 10 M fuel and 16 MiB. A long conversation
(~100 KiB and up) therefore exhausted fuel in `reshape_body`, and a 3 MiB
response exhausted memory in `parse_response`: the Cloud Code surface failed on
exactly the conversations users keep longest. Cost is linear in input — about 95
fuel and 7 bytes of memory per input byte — because a hook's work is decoding
and re-encoding its JSON.

## Architectural Decisions

**A call's fuel and memory are a declared base plus a fixed amount per byte the
host delivers into the guest — its input and every host-call result — with the
per-byte amounts set from measurement and enforced by a deterministic test.**

- `wasm_call_fuel(base, input) = base + 400 × input` and
  `wasm_call_memory(base, input) = min(base + 16 × input, 1 GiB)`
  (`nuo_protocol::wasm_limits`). 400 is ~4× the measured fuel rate; 16 is ~2× the
  measured memory rate. Both apply to the Tool and the Provider sandbox, per
  call, including calls on a reused stream session.
- The same credit is applied whenever a host import writes a result into guest
  memory (`http_request`, `state_get`, `env_get`, `fs_read`). A control-plane
  hook's input is a URL; its work is decoding the response. Measured live, the
  OpenDesign `fetch_catalog` hook spent 4.9 M fuel on a 15-model listing — half
  of a flat 10 M budget for a ~100-byte input — so a listing twice that size
  would have failed under an input-only rule.
- The manifest's `max_fuel` / `max_memory_bytes` keep their meaning as the
  **base**, with the same defaults (10 M, 16 MiB) and ceilings. The base is what
  bounds a runaway loop on a small call.
- The host builds every input, so the scaling is bounded by the host, never by
  the guest.
- **No further hot-path work.** At ~50 µs per stream frame a 100-token/s stream
  spends well under 1% of a core in the sandbox, and a request envelope costs
  milliseconds against a network round trip of hundreds. The byte-level fast
  path ADR-0001 listed is not built; pass-through is already free (an undeclared
  hook is never called), and stream sessions are already instantiated once.

### Normative Invariants Established

- **[INV-WASM-01] Budgets scale with delivered bytes**: every sandboxed call is
  granted `wasm_call_fuel` and `wasm_call_memory` of its encoded input, and is
  credited the same for every host-call result, never a flat budget. Enforced
  by `nuo_protocol::wasm_limits` being the only budget source for both
  sandboxes and by `provider::tests::delivered_bytes_raise_the_calls_budget`.
- **[INV-WASM-02] Shipped hooks keep headroom**: the shipped hot-path hooks,
  from a stream frame to a 3 MiB response, use at most half of their default
  fuel and memory. Enforced by
  `provider::tests::shipped_hooks_fit_their_input_proportional_budget`, which is
  deterministic because fuel counts instructions.

## Consequences & Trade-offs

- **Positive**: long conversations work on every hook-carrying surface; a small
  call is still tightly bounded; a budget change is checked against what ships.
- **Negative & Incurred Costs**: a guest whose cost is super-linear in its input
  can still exceed its budget on large inputs. That is a bug the test surfaces
  for shipped packages and `plugin test` surfaces for third-party ones.

## Discarded Alternatives (Negative Knowledge)

### Alternative A — Raise the flat defaults (rejected)

- **Why considered**: one number to change.
- **Why rejected**: a budget large enough for a 3 MiB response (~215 M fuel)
  lets a looping stream-frame hook burn hundreds of times its real cost before it
  is stopped. Size-independent budgets cannot bound both ends.

### Alternative B — Let each manifest tune its own budget (rejected)

- **Why considered**: packages know their workloads.
- **Why rejected**: a package author cannot know how long a user's conversation
  will grow; the input size is known only per call, and only to the host.

### Alternative C — Build the byte-level stream fast path (rejected)

- **Why considered**: ADR-0001 listed it as a mitigation.
- **Why rejected**: the measured per-frame cost does not justify a second,
  non-WASM execution path — which is the two-path defect ADR-0001 removed.
