# ai-router

One Worker API papering over rerank / embed / decision providers,
choosing automatically: free tier first, then cheapest
quality-passing, falling back on rate limit, error, or spend cap.
Drew's order 2027-01-02, priced from that day's API census.

## Routes

All POST routes need `Authorization: Bearer <token>` where the token
holds the route's capability (`ai:rerank`, `ai:embed`,
`ai:decision`, `ai:batch`, `ai:usage`, `ai:admin`, or `ai:*`) in
the `AI_ROUTER_TOKENS` secret (JSON `{"<token>": ["ai:rerank", ...]}`).
`AI_ROUTER_TOKENS_EXTRA` is a second table in the same shape,
unioned at auth time: a lane re-mints a least-privilege bearer by
setting that one secret, without replacing (revoking) the base
table. The Atlas enrichment bearer is filed by name as
`cloudflare.ai-router-token-enrichment` (caps rerank/embed/
decision/batch/usage, no admin); `cloudflare.ai-router-token` is
the mcpx ai.* bearer name.

- `POST /rerank` `{query, documents[], top_k?}` → scored results.
  Pool: Workers AI `@cf/baai/bge-reranker-base` ($0.003/1M) →
  Cohere `rerank-v3.5` → Voyage `rerank-3-lite` (200M free pool) when keyed.
- `POST /embed` `{text|texts[], space?}` → vectors.
  **Default space `atlas`**: yes, the query embed must use the same
  model as Atlas's stored vectors
  (`Snowflake/snowflake-arctic-embed-m-v2.0`, 768d) or cosine
  similarity is meaningless. That space routes to the fleet search
  service's pinned session and validates model+dims on every
  response. `space: "bge-m3"` (Workers AI, $0.012/1M) and
  `space: "voyage"` are explicit shadow-A/B or migration-re-embed
  opt-ins; pools never fall back across spaces.
- `POST /decision` `{state, questions, quality?}` → typed answers
  with probabilities. Pool: Clef-flash ($0.038/1M) → Clef →
  OpenCode Zen free (big-pickle, per-account keys) → Groq free → Jev → Clef → Mistral → OpenAI → Anthropic. Gemini leg present but DISABLED (pool + GEMINI_ENABLED=0). `quality: "precision"` leads with Clef.
- `POST /usage` → per-provider estimated spend today + cooldowns.
- `GET /health`, `GET /version`.

Workers AI carries 10,000 free Neurons/day, so it leads every pool.

## Caps and metering

Per-provider daily counters in KV (approximate guardrails, not
billing). `DAILY_CAP_USD` (default 1) caps estimated paid spend per
provider per UTC day; a capped or 429-cooling provider is skipped
and the pool moves on. Every response names the provider that
served, the routing trace, and the estimated cost.

## Deploy

`cf workers versions create --secrets-file <file>` from this
directory (cf CLI only; wrangler.toml is local-dev/test shape).
Secrets by name: `AI_ROUTER_TOKENS`, `SERVICE_TOKEN`,
`ACCESS_CLIENT_ID`, `ACCESS_CLIENT_SECRET`, optional
`VOYAGE_API_KEY`, `GEMINI_API_KEY`.

## Pool, free tiers, query log, notifications (2027-01-02)

- `GET /providers` / `POST /check` (admin): per-provider enabled/
  favor/mode, keyed?, health check (models endpoints), free-tier
  allowance + period, Cloudflare API check when CF token configured.
- `GET /pool`, `POST /pool` (admin): set enabled/favor/mode per
  provider; changes emit Live-feed events. Gemini stays disabled
  unless GEMINI_ENABLED=1.
- Every query recorded in KV 30d (redacted params, capped) with
  automatic cost calculation (provider usage tokens when returned,
  else estimated): `GET /queries`.
- Events (free-tier rollover daily/weekly/monthly, pool changes,
  cooldowns) queue in KV `GET /events` and push to PM Live feed
  when PM_LIVE_URL/PM_LIVE_TOKEN secrets are set. Hourly cron runs
  checks + rollover detection.
- `POST /batch/submit`, `GET|POST /batch/:id[/retrieve]`: submit/
  retrieve over the same pools, 7-day result TTL.
- Secrets by name: COHERE_API_KEY, OPENAI_API_KEY,
  ANTHROPIC_API_KEY, JEV_API_KEY, OPENCODE_API_KEYS (JSON array,
  one per account), GROQ_API_KEY, MISTRAL_API_KEY, VOYAGE_API_KEY,
  GEMINI_API_KEY (disabled), CF_API_TOKEN, CF_ACCOUNT_ID,
  PM_LIVE_URL, PM_LIVE_TOKEN.

## Cache + Atlas embed store (2027-01-02)

- Rerank/embed/decision responses are internally marked cacheable
  and reused from KV (30d, embed 90d); responses carry
  `cache: {cacheable, hit}` and hits cost $0. Security still
  executes on hits: capability auth before lookup, sensitivity
  re-checked, disabled-provider entries treated as misses.
  Secret/local-only tiers, secret-named params, and `cache:false`
  are never cached.
- `POST /cache/clear` (admin, `{kind?}`) bumps the cache
  generation; `GET /cache` shows generations + hit/miss and
  embed-store counters. Auto-invalidate: hourly check probes the
  Atlas service version and clears embed+rerank on change; the
  pinned Atlas model/dims are part of the embed cache key.
- Every embed is stored in Atlas and auto-categorized
  (deterministic local topic/kind, no model call) via waitUntil —
  never blocks the response (`atlas_store: "queued"`). With
  `TURSO_ATLAS_TOKEN` set it writes `router_embeds` in the Atlas
  shard (`ATLAS_SHARD_HOST` override); otherwise records queue in
  KV `embed-store:*` (90d) for drain. Blocked tiers store
  hash+vector only, never text.
  The secret must be the _shard write_ token
  (`turso.atlas-core-internal-fleet-repos-01-token` by name), not
  the retired group token `turso.atlas-rw-token`, which the shard
  host rejects with `auth role not found` (#37249). TURSO_ATLAS_TOKEN
  on ai-router is that shard token since version 7 (2027-01-02);
  `scripts/atlas/enrichment/drain_embed_store.py` drains any keys
  left in the KV queue (idempotent upsert, read-back, then delete).

## GCP GPU leg (2027-01-02)

No free-tier GPU exists on GCP: always-free is an e2-micro CPU VM,
Cloud Run's free tier covers CPU/memory only (never GPU seconds),
Colab/Kaggle are not APIs, trial accounts cannot add GPUs. The
real route is Cloud Run NVIDIA L4 scale-to-zero, ~$1.05/hr for the
smallest instance (4 vCPU/16 GiB, us-central1 list), billed per
instance-second with a 60s minimum and ~10 min idle linger — so
batch work amortizes, single sync calls pay cold start. Funded by
the $100/mo Ultra credits (~95 GPU-hours/mo if spent entirely);
router daily cap `GCP_GPU_DAILY_CAP_USD` defaults $3, deploy caps
max-instances 1. No PAYG top-ups.

Pool leg `gcp-gpu` (decision + embed space `gcp-gpu` + rerank when
its endpoint is set) speaks OpenAI-compatible to a vLLM service;
cost recorded from measured seconds. Health checks never probe it
(probing would wake and bill the GPU). Secrets by name:
`GCP_GPU_ENDPOINT`, `GCP_GPU_TOKEN`, optional
`GCP_GPU_EMBED_ENDPOINT`, `GCP_GPU_RERANK_ENDPOINT`, model
overrides. Provisioning: `gcp-gpu/deploy.sh` — blocked until the
project's Service Usage API is first enabled via Drew's console
sign-in (verified 403 2027-01-02), then Run/Artifact Registry APIs
and billing-credit confirmation. Gemini stays disabled.

## GCP GPU spend/pool policy (2027-01-02)

GPU is overflow only: pool tries it last for rerank/embed (Atlas
space only, validated)/decision, and only while free credit
remains (`GCP_GPU_FREE_CREDITS_USD`, default 100/mo;
`GCP_GPU_FREE_UNTIL` hard end). Off when credit is exhausted or
the next hour would exceed it, off aggressively when other pools
can handle it (2-minute warm window) or idle
(`GCP_GPU_IDLE_OFF_MINUTES`, default 10) via 5-minute cron tick.
Runtime spend accrues hourly against the credit; 80% warning and
every on/off emit Live-feed events (`gpu.on`/`gpu.off`).
Model ladder `GCP_GPU_MODELS` JSON [{id,hourly_usd,quality}]
picked for more hours slightly over higher quality.
Secrets by name: GCP_GPU_ENDPOINT, GCP_GPU_TOKEN,
GCP_GPU_CONTROL_URL (POST {action:start|stop,reason,model}).

## Scheduled Triggers

Both cron triggers are declared in `cloudflare.config.ts` (deploy source of truth) and `wrangler.toml` (local dev/test) and handled in `src/index.ts` (`scheduled`):

- `*/5 * * * *` — 5-minute GCP GPU spend/idle tick (`gpuTick`, aggressive off).
- `7 * * * *` — hourly provider health, Cloudflare API, and free-tier rollover checks (`runChecks`).

Fleet-wide inventory: [Fleet Schedule Registry (Surface 7)](../../doc/fleet-schedule-registry.md#surface-7--cloudflare-worker-cron-triggers-17-entries).

## Colab batch runner (2027-01-02)

Drew: use Colab (free GPU, interactive runtime — not an API).
`POST /batch/submit {target:"colab", items}` lands **held** instead of
pool-processing — Colab is never used automatically (Drew 2027-01-02).
Only an explicit manual trigger, `POST /batch/:id/release` (ai:admin),
makes it claimable; no cron or queue-depth threshold releases jobs.
A Colab notebook (`colab/runner.py`, run manually) then polls
`POST /batch/claim {runner_id, kinds?, lease_seconds?}` (ai:batch,

> =15s poll, one KV list per claim), computes, then
> `POST /batch/:id/complete {claim_token, results}`. Lease default
> 900s; expired leases are reclaimable; claim token stored only as
> SHA-256; complete validates item ids (partial:true to accept
> missing). Secret/local-only/sensitive items and secret-named
> params are refused for colab (external runtime). Embed results
> for Atlas space must come from the pinned model/dims.

## Colab repo notebooks + Atlas node summaries (2027-01-02)

Committed notebooks in `colab/notebooks/` (manual trigger only, design
in `colab/DESIGN.md`, shared logic `colab/repo_pipeline.py`) summarize/
classify/embed repos bottom-up (part -> file -> dir -> repo).
Results land in Atlas, not only the notebook:
`POST /atlas/node-summaries {nodes:[{node_id, node_kind, path,
sensitivity, summary, classifications, content_hash, embedding?}]}`
(ai:batch, 1..500) writes `atlas_node_summaries` in the Atlas Turso
shard (KV queue fallback); supplied embeddings must be Atlas-space
768d and go through the embed store. Sensitivity rides every record
for query pre-filtering.

## Search preprocess / rerank (Luna, 2027-01-02)

- `POST /search/preprocess` `{text, labels?}` (ai:decision) →
  `{terms, kind, labels, label_boosts, provider, model, effort,
fallback, routing, estimated_cost_usd, query_id}`. Pins
  `gpt-6-luna` at reasoning effort `low` on OpenAI (single-attempt
  pool leg); any failure falls back to deterministic synonym/filler
  rules (`provider: "deterministic-fallback"`, `fallback: true`).
- `POST /search/rerank` `{query, documents: [{id, summary}], top_n?}`
  (ai:rerank) → `{order: [ids], results, provider, model, effort,
fallback, ...}`. Reorders top-N (default 20) only, never filters;
  failure falls back to identity order, named in the response.
- `/decision` is not the Luna door: its contract is
  `{state, questions}` → `{answers}` with no model/effort/prompt pin.
  Client: `colab/search_query.py` (`luna_preprocess_fn`,
  `luna_model_fn`); design: `colab/DESIGN.md` + `colab/LABEL_POLICY.md`.

## Aggregated venues search (#37553)

- `POST /search/venues` `{query, venues?, limit?, preprocess?,
rerank?, queue_heavy?, venue_hits?, requestor?, sensitivity?}`
  (ai:decision) → one aggregated answer over ID + Atlas + graph +
  own/additional/peer graphs (default all). Luna preprocess
  (deterministic fallback, named), Atlas live via the atlas-search
  door, client-supplied `venue_hits` fused in (binary-local/peer
  graphs, Launchpad local index), ID/graph venues without an HTTP
  door returned as explicit `not_wired`. Fusion: RRF k=10 +
  ubiquitous-term dampening; optional Luna rerank top-20.
  Datetime/type classification and requestor context (profile >
  browser > IP geo, all attached) ride the response; the trace is
  stored+embedded. `queue_heavy: true` auto-queues a held Colab
  batch (manual release only). Core/design: `pkgs/id-search/`.
- **Streaming is the default client path.** `POST /search/venues/stream`
  (ai:decision) returns `text/event-stream`; `POST /search/venues` also
  streams when `stream: true` or the request `Accept`s
  `text/event-stream`, while `stream:false` (or absent with no SSE
  Accept) keeps the JSON response compatible. SSE events arrive in order
  as stages complete: `start`, `preprocess`, `venue` (one per venue as it
  completes, with status/hits and that venue's results), `global` (fused
  result + global-usage weights + optional Luna rerank), `personal`
  (per-user layer), `final` (full payload, same shape as the JSON
  response plus `cache`/`personalization`). A failing venue is reported
  in-band in its `venue` event and never kills the stream; auth/validation
  errors (400/403) are returned as JSON before the stream starts.
- **Personalization inputs** (all optional): `user_id` (or
  `requestor.id`), `user_additions` (user preprocess additions appended
  after global preprocess; the global stage sees both), and
  `personalization {activity[], previous_result_ids[], clicked_ids[],
history_ids[], global_weights{}}`. Pipeline: global preprocess + user
  additions → global rerank → personalized rerank. The global stage
  applies normalised public-usage weights at scale 0.02 **before** the
  personal stage; the personal stage applies history/click/previous boosts
  (slight, 7-day decayed) **after** the global rerank; optional
  `personal_rerank: true` Luna-reorders the personal top-20 with a named
  fallback. Every result carries a `provenance` signals array (venues plus
  `global-usage`, `personal-history`, `previous-search`, `click` as
  applicable) alongside the existing `venues`/`ranks`.
- **Split cache** (METER KV, TTL ~300s, fail soft): a global entry keyed by
  effective query+venues+limit+weights hash is shared by everyone; the
  personal entry is keyed user+global key+history hash and cached per user.
  Personal data never lives inside the global entry. Caching is used only
  when the request is `isCacheable`, has no client `venue_hits`, and is not
  sensitivity-blocked; the response/stream `final` carries
  `cache:{global, personal}` = `hit|miss|bypass`.
- **Activity + leaderboard**: `POST /search/activity` (ai:decision)
  `{user_id, item_id, kind, value?, visibility?}` records an aggregate;
  public by default feeds the global weights, private personalizes only its
  owner and is excluded from global. Kinds: click, view, interaction,
  playtime, score, replay, search, app_open. Variables decay on read (30-day
  global / 7-day personal half-life, log1p value, per-kind weights). Owner's
  search reads stored aggregates and merges inline personalization.
  `GET /search/leaderboard` (ai:decision) returns the top public items from
  global aggregates (bounded `limit`, max 100). Activity writes `503` with
  a named error when METER KV is absent; searches fail soft.

## Launchpad doc viewer backend (2027-01-02, #37583 / #37553)

- `GET /api/doc?repo=<owner/name>&ref=<sha-or-ref>&path=<path>` — the
  one unauthenticated route: public data only (Atlas public filter),
  served from the unauthenticated GitHub API, so private/missing
  repos and paths are a plain 404 JSON. Optional `GITHUB_TOKEN`
  secret raises the GitHub rate limit only; visibility is checked
  first and a private repo still 404s.
- File → `{repo, ref, sha, path, text, license, language, size,
  source, permalink, dynamic_main}` (`ref=main` resolves to `sha`;
  permalink `/doc/<repo>/main/<sha>/<path>`, dynamic
  `/doc/<repo>/main/<path>`, source = GitHub blob URL at the sha).
  Dir → `{entries: [full paths], readme, license, source, ...}`.
  This is the contract `pkgs/id-search/launchpad/web/app.js`
  `maybeDocView()` consumes.
- `license` is a best-effort expr tree (`["lic",id]` |
  `["and",[...]]` | `["or",[...]]`, mirroring `id_search.licenses`)
  from `LICENSE*`/`COPYING`/`NOTICE` files at the repo root and each
  ancestor dir of the path: filename + content SPDX-ish detection
  (Apache-2.0, MIT, BlueOak-1.0.0, …), AND of the distinct ids found,
  `null` when none.
- Guards: repo/ref/path validated (no `..` traversal), 1 MB size cap
  (413), binary/non-UTF-8 refused (415), GitHub rate limit surfaced
  as 429. Responses edge-cached (`s-maxage` 300 for moving refs,
  86400 for sha-pinned) and GitHub fetches CF-cached, to protect the
  unauthenticated GitHub budget.
