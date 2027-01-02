# Metric census F: Workers AI neurons + Vectorize

2027-01-02 ~13:48 UTC. $0, no GCP/Gemini. Wrangler banned; live
numbers via Cloudflare GraphQL (`aiInferenceAdaptiveGroups`,
token by name `cloudflare.api-token-day-to-day`) + `cf` CLI.
Recent PRs checked first: #37277 (9,984/day lane re-cut),
#37226/#37247 (ai-router cache + Atlas embed store), #37152/#37174
(free-tier-first pools, Gemini disabled), #37343/#37348 (Snowflake
768d hosted ONNX backfill, $0 neurons), #37290 (bge-m3 shadow).

## Live numbers

Workers AI, 2027-01-02 UTC day to 13:48 (10,000 free/day):
**7,541 neurons (75%)** — but the burn was 09:00-11:00Z lane
launches, before/at the #37277 re-cut; 12:00Z was 0 and 13:00Z 152. Prior 13 days: only 170 (2026-12-24, one llama-70b call).
The 3,637/day pace in the census brief is already stale; the
capped steady state is what matters now.

| Model                                 | Neurons today | Requests | n/req | Lane               |
| ------------------------------------- | ------------: | -------: | ----: | ------------------ |
| `@cf/baai/bge-m3`                     |         2,980 |      106 |  28.1 | shadow embeddings  |
| `@cf/cloudflare/clef-flash`           |         2,972 |      570 |   5.2 | classify + tagging |
| `@cf/ibm-granite/granite-4.0-h-micro` |         1,495 |      714 |   2.1 | summaries          |
| `@cf/baai/bge-small-en-v1.5`          |            95 |       18 |   5.3 | search probes      |
| `@cf/baai/bge-reranker-base`          |             0 |        5 |     0 | rerank             |

ai-router live: `/health` ok, Gemini disabled; `/cache` today
1 hit / 4 misses (20%, tiny n), embeds stored 1; `/usage`
15 Workers AI calls via router vs 1,408 account-wide requests —
**direct lanes bypass the router cache/pool almost entirely**.
Note: the allocation record (#37277) said account-wide neurons
were not exposed; `aiInferenceAdaptiveGroups` reads fine with
the day-to-day token, so per-model/day/hour truth is available.

Vectorize: **no index is wired anywhere** — no binding/config in
the repo, no code path queries it. `cf vectorize list` 403s: the
day-to-day token has no Vectorize scope, so index existence
cannot be listed with current credentials; usage is ~0 by
construction (nothing calls it). Atlas's incumbent vector store
is Turso (`vec_snowflake_m_v2_768_f32`, ~531k vectors, anti-join
lease, sensitivity-sharded) + `router_embeds`. Vectorize would
duplicate that store, add queried/stored-dimension billing, and
cannot hold the private/sensitive shards' rules — **do not
adopt**; revisit only for a public-tier serving subset if Turso
serving latency ever binds.

## Ranked reduction methods (savings / effort / quality)

1. **Cap the bge-m3 shadow slice 3,000 -> 1,000/day, enforced in
   code.** Saves up to 2,000 n/day (20% of free). Effort S.
   Quality: none lost — the shadow duplicates the Snowflake
   space (100% covered, $0 local ONNX); full bge-m3 coverage of
   ~524k eligible chunks at ~1.76 n/chunk is ~922k neurons, 92
   days of the entire free allocation, so it was always a
   sample; 1,000/day still grows it ~570 chunks/day. **APPLIED**
   (`MAX_NEURON_BUDGET` in `bge_m3_backfill.py`, registry slice
   - reserve 1,500 -> 3,500; total still 9,984 <= 10,000).
2. **Bound classification state 24,000 -> 6,000 chars head+tail.**
   Saves up to ~15.5 n per oversized legacy chunk (18k chars
   ~4.5k tokens x 3,455 n/Mtok). Effort S. Quality: neutral for
   chunks at the 6,000-char ingestion cap; both ends kept for
   the sensitivity questions. **APPLIED** (`state_text()` in
   `enrich.py`, direct + router-batch paths, estimator capped).
3. **Decision lanes via free non-neuron pools first** (OpenCode
   Zen / Groq legs already in ai-router): could take most of
   clef's ~2,972 n/day to ~0. Effort M. Quality UNPROVEN vs
   Clef typed answers — needs an A/B on stamped records before
   any favor change. Not applied blind.
4. **Merge tagging + classification into one Clef call** per
   chunk: saves duplicate state+schema (~950 tokens ~3.3 n per
   shared chunk). Effort L; schema-hash bump re-runs the corpus,
   so short-term it costs more than it saves. Rank only.
5. **Cache hit rate:** enrichment anti-joins already dedup by
   content hash, so cache only helps repeat rerank/decision
   queries (measured 1/5 today). Routing direct lanes through
   ai-router gains cache + pool fallback at one extra hop;
   savings = repeat rate, currently unmeasured at scale.
6. **Batching:** neurons are per-token; batching (embed 32/call,
   router batch tagging) saves overhead/latency, **zero
   neurons**. Already done where it helps.
7. **Smaller models:** already at the floor — granite-micro is
   the cheapest credible generator, clef-flash is the flash
   tier, reranker-base rounds to 0 n; bge-small for the shadow
   would break space comparability, its whole purpose.
8. **Embedding reuse/store:** done — query embeds use the $0
   Atlas Snowflake space, every router embed lands in Atlas
   (`router_embeds`), backfill is local ONNX. The only neuron
   embeddings left are the bge-m3 shadow (item 1).
9. **Account-wide circuit breaker:** lanes cap by estimate; a
   pre-flight `aiInferenceAdaptiveGroups` read (proven above)
   in each workflow would stop late-day runs before paid
   neurons. Effort M. Recommended follow-up, not applied here.

## Applied + verification

This PR: items 1-2 + registry + this record. Tests:
`test_enrich` + `test_bge_m3_backfill` 21/21 (new oracles:
state bound head/tail + estimator cap; shadow slice = 1,000).
`bge_m3_backfill.py --batch --neuron-budget 3000` now exits 2
before any network call. No deploy: enrichment scripts run from
`main` in Actions; ai-router untouched. Post-merge verify:
GraphQL day total unchanged by the merge itself (caps bind on
next runs), registry total 9,984.
