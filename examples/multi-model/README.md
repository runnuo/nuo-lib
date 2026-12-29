# Draft and Review with Two Models

[dual-review](plugin.toml) is an ABI 2 native pipeline. `explore` receives the task and drafts an answer; `skill` receives the original task along with the draft treated as untrusted data. The second step's answer becomes the report. The package declares only role order and operations—the local owner specifies which model, service endpoint, and budget each role may use.

## Try it on loopback services first

Run from the `nuo-lib` root directory. Requires sibling checkouts of `nuo-server-local`, `nuo-cli-local`, and `nuo-agent`, plus configured local build dependencies. The staging script writes the workflow package only into a new directory:

```sh
export NUO_TEST_MULTI_MODEL_EXT="$(mktemp -d)/dual-review"
python3 -B examples/multi-model/stage.py "$NUO_TEST_MULTI_MODEL_EXT"
(
  cd ../nuo-server-local
  cargo nextest run --locked -p nuo-server --test e2e --profile e2e \
    --run-ignored only --no-tests fail --no-fail-fast \
    -E 'test(schedules::app::multi_model::)'
)
```

The [three process tests](../../../nuo-server-local/tests/e2e/schedules/app/multi_model.rs) install the package into an isolated instance with a parent session, two model services, and a separate default service. Tests use mock keys and synthetic pricing, with each successful reply reporting 5 input tokens and 1 output token:

| Case | Primary connection calls | Review connection calls | Workflow charge |
| --- | ---: | ---: | --- |
| Each connection handles one step | 1 | 1 | 14 + 28 = 42 nano-USD |
| Primary price exceeds cap; review connection authorized for both steps | 0 | 2 | 28 + 28 = 56 nano-USD |
| Primary returns explicit unbilled 429; review connection allowed to draft | 1 | 2 | 0 + 28 + 28 = 56 nano-USD |
| Review connection revoked while waiting on 429 | 1 | 0 | Known 0, task fails |
| Primary responds with HTTP 307 redirect | 1 | 0 | Incomplete settlement, task fails |

Every case verifies that the default service receives zero new workflow requests. The tests also cover private-data grants, role restrictions, rate-card price increases, endpoint changes, schedule budgets, and connection balances.

## Configure in a local instance

1. Save a parent session configured with a default model. Prepare two OpenAI Chat Completions connections using static keys stored in the connection credential manager. Verify the actual model catalogs, service endpoints, context limits, and USD rate cards. Relays can use `provider/model` to reference an upstream published rate card. After changing provider packages, reload providers or restart the server.
2. In the same terminal as above, run `nuo-server app install "$NUO_TEST_MULTI_MODEL_EXT"` and record the returned `sha256`. Installing a package does not activate any schedule automatically.
3. Merge the configuration below into that instance's `server.toml`, preserving existing grants and schedules. Replace `THREAD_ID`, `DIGEST`, the two sample connections, providers, models, and API root endpoints, and set cost limits according to actual pricing. `.example` domains are placeholders only. Never put secrets in configuration files:

```toml
[collaboration]
spawn = ["explore", "skill"]

[[schedules]]
id = "review-example"
session = "THREAD_ID"
role = "explore"
prompt = "Draft and review a reader-facing library closure notice. The library closes at 3:00 PM on Friday."
on_event = "review-request"
max_runs = 1

[schedules.app]
id = "dual-review"
sha256 = "DIGEST"
state_version = 1
max_tasks = 2
delegates = ["skill"]
max_cost_nano_usd = 1000000000

[schedules.app.routing]
private = true
max_nano_per_m = 10000000
fallback_on_rate_limit = false

[[schedules.app.routing.routes]]
roles = ["explore"]
connection = "draft"
provider = "relay-a"
model = "lab/mock-1"
endpoint = "https://draft.example/v1"
allow_private = true

[[schedules.app.routing.routes]]
roles = ["skill"]
connection = "review"
provider = "relay-b"
model = "peer/mock-2"
endpoint = "https://review.example/v1"
allow_private = true
```

Reload server configuration, confirm the schedule is waiting for events, and trigger one run. Real models may incur charges; test first with non-sensitive tasks:

```sh
nuo action --inspect review-example
nuo action review-example run review-001
nuo action --manage review-example
nuo-server schedule show review-example
```

Inspect each step's role, request count, tokens, charge, and `incomplete` flag in `app.charges`. Whenever `incomplete=true`, reconcile against your provider invoice first. Server logs record candidate connections, providers, models, whether a request was sent, and the outcome. Tasks, drafts, and reports may be stored or shared by the workflow.

## Allowed fallbacks

- Up to 8 routes may be declared, evaluated in order, and they must cover every workflow role. `private=true` applies to the entire workflow, including output from earlier steps; only targets with `allow_private=true` may receive requests. Other schedules cannot subscribe to a private workflow via `on_change` or `share_from`. The owner must still review tool, page-read, and report-sharing permissions separately.
- Each request sends only the current step's text, without parent session history, session identifiers, or tool lists. Only HTTPS endpoints or loopback-IP HTTP endpoints are accepted; the host appends `chat/completions` to the root URL and disables redirects. If credentials are missing, the model is unavailable, or price/budget constraints fail before sending, the host checks the next route for that role and stops if none qualify.
- To allow the review model to take over drafting, first change the second route's `roles` to `["explore", "skill"]`. Enable `fallback_on_rate_limit=true` only after verifying that the provider's HTTP 429 means the request was not executed and will not be billed. Timeouts, disconnects, redirects, missing usage data, or malformed responses never trigger forwarding. Do not treat automatic fallback as a guarantee of independent cross-provider review.
- 1 USD equals 1,000,000,000 nano-USD. `max_nano_per_m` bounds per-million-token prices for input, output, and cache read/write across all time windows and tiers; the example cap is $0.01 per million tokens. Models without a published rate card cannot be used, and a `-free` suffix in a model name never substitutes for a rate card.
- Before each send, the host reserves `(full input window × highest input/cache rate + max output × highest output rate) / 1,000,000`, rounded up (estimating max output as the full window if undeclared). This bound must simultaneously fit within task, cycle, schedule, and applicable local connection balances. Upon success, billing uses the rate card active at send time and actual reported usage.
- Upper bounds rely on accurate model declarations and assume cached tokens are part of input tokens. Local daily and total connection limits are checked against the current ledger snapshot, so concurrent tasks can still contend for remaining balance. Isolated inference does not support session balances or non-USD local limits. Interactive sessions and schedules without `routing` retain their existing behavior.
