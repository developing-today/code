# ai-router

One Worker API papering over rerank / embed / decision providers,
choosing automatically: free tier first, then cheapest
quality-passing, falling back on rate limit, error, or spend cap.
Drew's order 2027-01-02, priced from that day's API census.

## Routes

All POST routes need `Authorization: Bearer <token>` where the token
holds the route's capability (`ai:rerank`, `ai:embed`,
`ai:decision`, or `ai:*`) in the `AI_ROUTER_TOKENS` secret
(JSON `{"<token>": ["ai:rerank", ...]}`).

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
