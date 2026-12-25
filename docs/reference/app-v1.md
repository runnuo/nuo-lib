# Nuo decision application ABI 1

An application ships a UTF-8 `app.toml` (8 KiB maximum) and an import-free
`app.wasm` (4 MiB maximum). The manifest requires integer `abi = 1`, `id`
(1–48 ASCII letters, digits, hyphens or underscores), `version` (1–64 ASCII
alphanumerics or .+-), positive integer `state_version` and `roles` (1–8
distinct role IDs). Reject unknown keys. The revision is lowercase SHA-256 of
the concatenation of ASCII `nuo.app/1`, a zero byte, the unsigned 64-bit
big-endian manifest byte count, and the exact manifest and module bytes.

## Call boundary

Each decision uses a fresh instance, no imports, one exported `memory`,
at most 16 MiB linear memory, one table of at most 16,384 elements and
30 million wasmi fuel units including startup. The host calls
`nuo_input(i32 byte_count) -> i32`, writes the event at the returned positive
offset and calls `nuo_decide() -> i64`. High 32 bits contain the result
offset, low 32 bits its byte count. Both values are unsigned. Bounds violations,
traps, invalid JSON or an unsupported action fail the cycle. Input is at most
512 KiB, output at most 96 KiB. Both are UTF-8 JSON without terminators.
Rust authors can use [export_app!](../../crates/nuo-app-sdk/src/lib.rs).

## Event and actions

The initial event for a one-shot job can look like this.

```json
{"abi":1,"instance":"audit","cycle":1,"started":100,"now":100,
 "interval_secs":null,"objective":"Review a change","settings":null,
 "state":null,"remaining":2,"pages":[],"results":[]}
```

`instance` is the schedule ID. `cycle` is the durable attempt number.
Times use Unix seconds. `started` stays fixed, `now` updates at each step.
The owner supplies the objective, settings and page grants. State starts as
null and remains the last committed JSON value throughout the cycle.
The guest emits exactly one action on each call.

| JSON action | Host behavior |
| --- | --- |
| `{"action":"run","role":"explore","prompt":"Review tests"}` | Reserve one remaining model task, check the manifest and active grants and run a read-only child. Prompt limit 32 KiB. |
| `{"action":"read","role":"scout","url":"https://example.org/"}` | Check one owner-listed URL with the authorized reader. Each URL is usable once per cycle. No model task is consumed. |
| `{"action":"commit","state":{},"success":true,"report":"Done"}` | Atomically settle state up to 64 KiB and a nonempty report up to 16 KiB. A failed result may save diagnostics. |

After a child, the next event appends a result with `role`, nullable `answer`
(maximum 16 KiB) and nullable `observation`. An observation contains `url`,
`digest` and `quoted_fields`. The digest covers the complete reader result
as the compact JSON array [url, reader, title, markdown]. The host records a
single complete matching reader call. For a model answer it lists top-level
nonblank JSON string fields appearing verbatim in the Markdown, examining up to
16 fields with names up to 64 bytes. This proves occurrence only. Missing
answers and observations must be handled explicitly. The host never trusts
guest output as a grant or a provider usage record.

An interruption consumes the attempt. The next cycle receives only the last
committed state and a higher cycle number. Do not infer successful work from
a gap. Keep state compatible across revisions sharing a state version.
