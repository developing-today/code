# C5 empirical context-probe ledger (task 23761, first runnable slice)

Status: runnable bounded measurement slice landed; no live context ceiling is claimed.
Recommendation-only boundary holds: no routing configuration was changed.

## Exact wired free leaf inventory (derived, not hand-copied)

Source of truth: `bin/free-context-probe.mjs --inventory-only` reads
`.opencode/opencode.jsonc` (`experimental.model_routes` plus
`experimental.provider_routes` alias expansion).

- Curated plan ids: 20 (`FREE_PLAN_IDS` in the harness).
- Direct provider/model leaves on 2026-11-25: **119** (56 configured
  targets expanded through shared provider routes such as `google-free`,
  `zen-plans`, and `opencode-go-plans`).
- Every leaf is tagged `contextSource: provider-published` until a live
  sentinel pass promotes exactly that leaf to `empirically-tested`.
  Catalog `limit.context` values are not test results.

Regenerate: `node bin/free-context-probe.mjs --inventory-only --out target/fleet-output/free-context-inventory.json`

## What this slice proves

- Offline suite `node --test bin/free-context-probe.test.mjs` (15 tests):
  inventory oracle (configured plan targets, alias expansion, no
  `opencode-route/*` wrappers), deterministic sentinel payload oracle,
  narrowed rate/auth/context classification oracle (HTTP 413 alone is not
  a context proof; only explicit context signals classify as
  `fail-context`), provenance oracle, strict argv rejection (unknown,
  duplicate, and mutually exclusive flags), and a no-network inventory
  CLI run — plus the direct-adapter family added by the later slices:
  the adapter registry covers the source-backed non-Kilo families and
  excludes keyless Kilo, the adapter fails closed before any network
  call on an unsupported provider, on a model outside the wired
  inventory, and on a missing named credential, it enforces the output
  cap before and after the call, the probe budget is hard-bounded at
  five calls and fails closed when exhausted, the happy path records
  the serving leaf and credential source by name only, and the CLI
  live direct probe fails closed with no credential and writes no
  record.
- Dry-run manifest builds one deterministic payload shape per leaf with
  explicit cost controls (`--max-probes`, `--timeout-ms`,
  `--max-input-tokens`, one attempt per leaf, zero network calls).
  The chars/4 input figure is labeled a rough preflight estimate, not a
  provider tokenizer oracle.
- Live mode is one keyless Kilo call only (`--live` requires exact
  `--leaf kilo/kilo-auto/free` and `--max-probes 1`, fixed 8-block
  payload, 64-token output cap, bounded body read), records requested
  leaf, response model / serving leaf, input shape, server-reported
  usage, latency, and failure reason, and never logs credentials or raw
  error bodies. Exit status keys on HTTP 200, not on the sentinel
  alone. All other leaves remain dry-run. A later slice (slice 4,
  task 26036) added a second live shape beside the Kilo call: the
  credentialed direct adapters — one bounded live call through a
  named credential, failing closed before any network call when the
  provider, model or credential is not wired, with the probe budget
  hard-bounded at five calls; the offline suite above pins both
  shapes.

## Live probes run in this slice

One keyless Kilo smoke probe, 2026-11-25
(`node bin/free-context-probe.mjs --live --leaf kilo/kilo-auto/free
--max-probes 1`; record:
`pm-stack/book/llm-plans/evidence/c5-kilo-free-smoke-2026-11-25.json`):

- HTTP 200, sentinel returned (`pass-sentinel`), ~1 s latency,
  response model `reflection/beam-free`
  (serving leaf `kilo/reflection/beam-free`, upstream provider not
  reported by the gateway), server-reported usage 271 in / 60 out.
- This is a small sentinel smoke probe only (fixed 8-block payload,
  64-token output cap), not a context-ceiling test. No context value is
  promoted: the record stays `contextSource: provider-published`.

## Remaining work (explicit ledger)

1. On the authorized host, run one `--live` probe per representative leaf
   (one per plan first: 20 probes, `--max-probes 1`, `--timeout-ms 30000`,
   small `--max-input-tokens`), capture the JSON records, and file the
   serving-leaf attribution table (requested vs served, usage, reason).
2. Binary-search each wired leaf per the payload family: highest
   repeatable pass and first repeatable fail with the end sentinel;
   repeat the boundary once to reject transient provider errors.
3. Controlled routing comparison with stated conditions: same prompt set
   through `openrouter-free-plan` vs direct leaves and through
   ordered vs weighted vs round-robin free clusters, recording per-leg
   attempts, rate-limit walls, and fall-through behavior.
4. Promote only passing leaves to `empirically-tested` with date, request
   shape, accepted input tokens, server-reported usage, and outcome; keep
   every other leaf at `provider-published`.

## Safety notes

- Kilo `kilo-auto/free` measures the router, not a stable model: key
  results by actual serving leaf.
- OpenRouter `:free` needs serving-leaf telemetry; route success alone
  does not prove an OpenRouter completion (B6 precedent).
- SambaNova stays excluded (402 payment-required); Cloudflare stays
  excluded (revoked credential) until fresh successful probes exist.

## Slice 3 (2026-11-27, task 25259) — representative dry-run + Kilo repeat

Recommendation-only boundary holds: no routing configuration changed.
Harness reused as-is from PR #15006; no harness code changed.

### Reproducible commands (run from repo root, origin/main `75996dcc9c`)

- Offline suite: `node --test bin/free-context-probe.test.mjs` → 7/7 pass.
- Fresh inventory: `node bin/free-context-probe.mjs --inventory-only`
  → 119 direct leaves, 20/20 plans present, zero missingPlans.
  Matches the slice-1 baseline (119 leaves).
- Representative dry-run (one leaf per plan, zero network):
  for each of the 20 FREE_PLAN_IDS,
  `node bin/free-context-probe.mjs --dry-run --plan <plan> --max-probes 1 --max-input-tokens 8000`
  → record `pm-stack/book/llm-plans/evidence/c5-representative-dryrun-2026-11-27.json`
  (20 representatives, fixed 8-block sentinel payload, ~128–164 approx tokens each).
- Kilo live re-probe (repeatability check, one keyless call):
  `node bin/free-context-probe.mjs --live --leaf kilo/kilo-auto/free --max-probes 1`
  → record `pm-stack/book/llm-plans/evidence/c5-kilo-free-rerun-2026-11-27.json`.
- Routing-comparison dry-run leg (zero network):
  `node bin/free-context-probe.mjs --dry-run --plan openrouter-free-plan --max-probes 11 --max-input-tokens 8000`
  → 11 same-shape payloads (~128 approx tokens each), staged at
  `target/fleet-output/c5-routing-openrouter-leg.json` (regenerable; not committed).

### Captured outcomes

- Kilo rerun 2026-11-27T00:33:43Z: HTTP 200, outcome `pass` (http-200) but
  NOT `pass-sentinel` — the end-sentinel criterion from 2026-11-25 did not
  reproduce. Serving leaf rotated: `kilo/reflection/beam-free` (11-25) →
  `kilo/nvidia/nemotron-3.5-super-vl:free` (11-27). Usage 245 in / 64 out —
  output exactly at the 64-token cap, consistent with truncation before the
  sentinel (or non-following model). Latency 1634 ms vs 1067 ms prior.
- Ledger note confirmed empirically: `kilo-auto/free` measures the router,
  not a stable model. A single `pass-sentinel` is not a ceiling and does not
  transfer across serving leaves.
- Promotion: none. Every leaf stays `contextSource: provider-published`,
  including Kilo (rerun failed the sentinel criterion).

### Controlled routing comparison — status: live leg BLOCKED, design preserved

- Blocker: the harness live adapter is keyless-Kilo-only by construction
  (`--live` rejects any other `--leaf`). There is no credentialed live
  adapter for `openrouter/*:free` or for direct free leaves, and this slice
  does not add network capability. So no live same-prompt comparison
  (openrouter-free-plan vs direct leaves; ordered vs weighted vs
  round-robin) could run.
- Preserved evidence: the dry-run openrouter leg (11 identical-shape
  payloads) is staged for the future live adapter; direct-leaf counterparts
  are the 20 representatives above. Live comparison design: same sentinel
  payload through each leg, record per-leg attempts, rate-limit walls
  (429s), serving-leaf attribution, and fall-through behavior.
- Notable cross-evidence (observational only): the Kilo router served
  `nvidia/nemotron-3.5-super-vl:free` on 11-27, a model family also present
  on the openrouter-free-plan leg. No routing claim follows; recorded for
  the future comparison.

### Harness gap noted (recommendation, not changed in this slice)

- The live record persists `outcome`/`reason` but not the underlying
  `sentinelReturned` boolean; `pass` (HTTP 200) vs `pass-sentinel` is
  recoverable only by re-reading the outcome string. Recommend persisting
  `sentinelReturned` explicitly in a future harness slice.

### Remaining work (updated)

1. Credentialed live adapters (one per provider family, same cost controls:
   one attempt, strict timeout, sanitized metadata) are the precondition
   for ledger items 1–3 (per-plan live probes, binary-search ceilings,
   live routing comparison). Until then, live work stays Kilo-smoke-only.
2. Binary-search ceilings remain unstarted (need live adapters).
3. Ordered vs weighted vs round-robin cluster comparison remains unstarted
   (needs live adapters + pool-steward coordination; policy only here).

## Slice 4 (2026-11-27, task 26036) — credentialed direct adapters + capability matrix

Recommendation-only boundary holds: no routing configuration changed, no
provider configuration changed, no live call was made by this slice.

### What landed

- `bin/free-context-probe.mjs` gains credentialed direct adapters
  (`DIRECT_ADAPTERS`, `resolveDirectAdapter`, `runDirectProbe`,
  `createProbeBudget`) for three source-backed OpenAI-compatible provider
  families: **groq** (`https://api.groq.com/openai/v1/chat/completions`,
  credential env `GROQ_API_KEY`, Groq OpenAI-compatibility docs),
  **nvidia** (`https://integrate.api.nvidia.com/v1/chat/completions`,
  credential env `NVIDIA_API_KEY`, NVIDIA API Catalog getting started),
  and **openrouter** (`https://openrouter.ai/api/v1/chat/completions`,
  credential env `OPENROUTER_API_KEY`, OpenRouter docs). Kilo stays on
  its separate keyless path.
- Fail-closed contract, all checks BEFORE any network call: unsupported
  provider, exact leaf absent from the wired inventory, output cap above
  the hard cap (64 tokens), named credential env var absent or empty,
  missing explicit call budget, or budget exhausted. Run budgets are
  hard-bounded at 5 live calls (`DIRECT_PROBE_MAX_CALLS`); the CLI live
  path uses a budget of exactly 1. A provider that reports output beyond
  the requested cap invalidates the measurement (`fail-cap`), never a
  pass. Credentials travel only in the Authorization header; records
  carry the env var NAME (`credentialSource: env:<NAME>`), never a value.
- `--live` now accepts an exact direct leaf (e.g.
  `--leaf groq/openai/gpt-oss-120b --max-probes 1`) alongside the Kilo
  leaf. A fail-closed probe writes no record and exits 4.
- Live records now persist `sentinelReturned` explicitly for both
  adapters — the slice-3 harness gap noted above is closed.
- Offline suite: `node --test bin/free-context-probe.test.mjs` → 15/15
  pass (7 pre-existing + 8 new). The new tests name their oracles:
  fail-closed paths leave the mock-fetch call count at zero; the happy
  path keys the serving leaf by the response-reported model, carries the
  64-token cap in the request body, and contains no credential value; a
  CLI spawn with `GROQ_API_KEY` scrubbed exits 4 with
  `missing-credentials` and writes no record.

### Live leg — not run; capability matrix is the deliverable

No non-Kilo credential is provisioned in this lane's environment: an
env-var NAME check on 2026-11-27 found zero provider key names (no
`GROQ_API_KEY`, `NVIDIA_API_KEY`, `OPENROUTER_API_KEY`, or any
`*API_KEY` name; values were never read). Per the task's fallback, this
slice delivers the source-backed capability matrix instead of a live
comparison — full matrix with per-family prerequisites:
`pm-stack/book/llm-plans/evidence/c5-slice4-capability-matrix-2026-11-27.json`.

Summary (representative leaf → prerequisite):

- groq `groq/openai/gpt-oss-120b` → provision a Groq Free Plan key as
  `GROQ_API_KEY` on the probe host, then one bounded `--live` call.
- nvidia `nvidia/nvidia/nemotron-3-ultra-550b-a55b` → generate a free key
  at build.nvidia.com/settings, provision as `NVIDIA_API_KEY`, then one
  bounded `--live` call.
- openrouter `openrouter/inclusionai/ling-3.2-flash:free` → provision
  `OPENROUTER_API_KEY`, then one bounded `--live` call; key results by
  the response-reported model (router caveat, B6 precedent).
- zai, google.muse, _commandcode-free, exaone → no adapter: no
  source-verified direct endpoint/credential name recorded, or the wired
  leaf is an internal route name rather than a direct provider identity.
  Prerequisite per family is in the matrix JSON; endpoints and credential
  names must be source-verified, never guessed.
- opencode zen/go route families (11 of 20 plans) → excluded by design:
  aggregator routes; probing them measures the router.

### Acceptance mapping for #9573

- Advances item 3's precondition: the free-provider inventory now has a
  credentialed exact-leaf probe path for three provider families.
- Item 3 is NOT completed: no live exact-leaf measurement has run (no
  credential provisioned), no context value is promoted (every leaf
  stays `contextSource: provider-published`), no free path is wired in
  front of a production path, and fall prevention is not demonstrated.
- Item 2's controlled routing-mode comparison remains unmeasured; this
  slice does not claim it. Item 1 was delivered by PR #11979.

### Remaining work (updated)

1. Provision ONE named credential above on the probe host and run the
   first bounded direct comparison: the same sentinel payload through a
   direct leaf and through the existing routed path where the same model
   is available (≤5 live calls total, 64-token output cap), recording
   serving-leaf attribution in this ledger.
2. Binary-search ceilings per leaf (needs step 1's live adapters proven;
   the payload-size control it needs landed in slice 5 below).
3. Ordered vs weighted vs round-robin cluster comparison (needs live
   adapters + pool-steward coordination; policy only here).

## Slice 5 — configurable live payload size (task 26844, 2026-12-02)

### What changed

- `--live` accepts `--payload-blocks <n>`: a strictly parsed decimal
  integer in [1, 65536] (`PROBE_MAX_BLOCKS`; 65536 blocks is about 4.5M
  chars, ~1.13M rough tokens, enough to bracket windows up to about 1M tokens).
  Leading zeros, signs, exponents, hex, whitespace and out-of-range values
  are usage errors (exit 2). The option is refused without `--live`.
- The default stays 8 blocks, and the default request body is
  byte-identical to the pre-slice request (tested against the exact
  pre-slice prompt). The end sentinel stays last at every size.
- The `--max-input-tokens` guard (default 8000) is checked from lengths
  alone before the payload string is built and before any adapter or
  fetch runs. A larger probe therefore needs BOTH flags raised
  explicitly. The 64-token output cap, exact-leaf check, direct-adapter
  credential gate and one-call live budget are unchanged.
- Live records now carry `payloadBlocks`. A non-default size is noted as
  one context-boundary point, never a ceiling: promotion to
  `empirically-tested` still needs repeatable passes and fails at the
  bracketing sizes.
- Offline suite: `node --test bin/free-context-probe.test.mjs` → 21/21
  (15 pre-existing + 6 new). Oracles: the mock adapter receives exactly
  the selected block count with the sentinel last; invalid, over-budget
  and uncredentialed probes leave the mock-fetch call count at zero; the
  default Kilo request body deep-equals the pre-slice body; CLI spawns
  with bad sizes exit 2 and write no record.

### Command shape for a bounded context-boundary measurement

One point per command, one live call each. A block is 69 chars and the
instructions plus sentinel add 102 chars, so the guard's rough estimate
is `ceil((69 * n + 102) / 4)`; set `--max-input-tokens` just above it:

```
node bin/free-context-probe.mjs --live --leaf <provider/model> --max-probes 1 \
  --payload-blocks <n> --max-input-tokens <ceil((69*n+102)/4)+32> \
  --out pm-stack/book/llm-plans/evidence/c5-ctx-<provider>-<n>-<date>.json
```

Search procedure per leaf: start at the published window's 50% size,
then bisect between the highest `pass-sentinel` and the lowest
`fail-context`, re-running each bracket point once to confirm it
repeats. Stop on any `fail-rate`, `fail-auth` or `fail-cap`, which are
not context results. Every call counts toward the leaf's daily free
quota; keep a leaf's search to the slice-4 hard bound of 5 calls per run
and resume on a later run if needed.

### Acceptance mapping for #9573

- Advances item 3's precondition: the harness can now size a live
  exact-leaf probe, so the remaining ceiling measurement needs only a
  provisioned credential (or the keyless Kilo leaf) and operator runs.
- No live call was made in this slice; no context value is promoted.

## Slice 6 — one keyless Kilo point at 512 blocks (task 27192, 2026-12-03)

Evidence: [`evidence/c5-kilo-512-2026-12-03.json`](evidence/c5-kilo-512-2026-12-03.json).

One live call, made from a GitHub-hosted runner (Node 22) with the
command below. Output cap, timeout and attempt count were the defaults;
the input guard was 9,000 rough tokens.

```
node bin/free-context-probe.mjs --live --leaf kilo/kilo-auto/free --max-probes 1 \
  --payload-blocks 512 --max-input-tokens 9000 --timeout-ms 30000 \
  --out pm-stack/book/llm-plans/evidence/c5-kilo-512-2026-12-03.json
```

| Field                 | Value                                                                             |
| --------------------- | --------------------------------------------------------------------------------- |
| Requested leaf        | `kilo/kilo-auto/free`                                                             |
| Actual serving leaf   | `kilo/reflection/beam-contributor` (response model `reflection/beam-contributor`) |
| Payload               | 512 blocks, 35,355 chars, rough estimate 8,858 tokens                             |
| Server-reported usage | 12,871 input, 64 output                                                           |
| Latency               | 1,158 ms, HTTP 200                                                                |
| Outcome               | `pass` / `http-200`; sentinel **not** returned                                    |

What this point shows:

- The request was accepted at about 12.9k server-counted input tokens,
  so this serving leaf did not reject the payload on size. It is not a
  `fail-context` result.
- The sentinel was not echoed, and output hit the 64-token cap. The
  harness records that as a plain HTTP pass, not `pass-sentinel`, so it
  is not evidence that the model attended to the end of the payload.
- `kilo-auto/free` routed to a different model than the earlier smokes
  recorded. Results are keyed by the actual serving leaf, so this point
  belongs to `kilo/reflection/beam-contributor`, not to the auto route.
- The server counted about 45% more input tokens than the rough
  chars/4 estimate on this payload. Guards set from the estimate leave less headroom
  than they appear to.

This is one point, not a tested ceiling. `contextSource` stays
`provider-published`, and no provider or routing configuration changed.

An earlier attempt from the agent sandbox failed DNS before any request
left the machine (`fail-transient` / `request-error`). It made no
provider call and is not counted.

### Remaining work (updated)

- Bracket this leaf: repeat 512 blocks once to check it repeats, then
  try a larger size, under the slice-4 bound of 5 calls per run.
- Decide whether a sentinel miss with HTTP 200 should get its own
  outcome class (for example `pass-no-sentinel`), so ledgers don't read
  it as a pass.
