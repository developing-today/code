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
  Voyage `rerank-3-lite` ($0.02/1M, 200M free pool) when keyed.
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
  Gemini fallback when keyed. `quality: "precision"` leads with Clef.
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
