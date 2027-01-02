# Atlas embeddings lane 5/8 — cycle 3 (#37138)

2027-01-02 (CST). $0 spend: Workers AI free Neurons only; no GCP, no
Gemini, no paid fallback. Cloudflare through the `cf` CLI only
(wrangler banned). Secrets by name only; no secret value printed.

## What this cycle did

1. Census of all 29 scan shards (counts only; secret text never read).
2. **Drained the ai-router KV `embed-store:*` queue into Atlas and fixed
   the direct path** so new embeds no longer queue there (#37249).
3. **Bounded bge-m3 shadow batch**: 128 chunks, 225.3 Neurons, inside the
   3,000/day embeddings cap.
4. Independent read-back census after.

## Census before (2027-01-02 ~11:55 UTC)

| space                                      | rows                      | eligible | coverage    | bad dim | orphans |
| ------------------------------------------ | ------------------------- | -------- | ----------- | ------- | ------- |
| Snowflake 768 `vec_snowflake_m_v2_768_f32` | 531,522 of 532,139 chunks | —        | **99.884%** | 0       | 0       |
| bge-m3 1024 `vec_bge_m3_1024_f32` (shadow) | 2,325                     | 524,360  | 0.443%      | 0       | 0       |

Shard chunks: 532,139 across 29 shards (28 internal + 1 secret).
Eligibility (`personal`+`shareable`): 524,360; excluded by policy 7,779
(6,941 local-only + 838 secret-bearing; the secret shard is counted only
by its `chunks` table, its text is never leased).

The 617-chunk Snowflake gap is all in `atlas-core-internal-fleet-repos-03`
and is newly ingested data, not a write from this lane: cycle 1 verified
531,522/531,522 = 100%. Filed as its own issue (see below).

bge-m3 before was 2,150 from cycle 1 (`misc-01` 1,014, `cloudflare-01`
1,136) plus 175 rows that appeared in `media-01` since.

## (a) embed-store drain + direct-path repair (#37249)

Root cause: `TURSO_ATLAS_TOKEN` on the `ai-router` Worker held the
retired group/monolith token `turso.atlas-rw-token`; the shard host
rejects it (`auth role not found`), so PR #37247's KV fallback queued the
record instead of writing `router_embeds`.

- Live deployment was version 3 (`95236ade`, pre-fallback code) while the
  merged fallback code was version 6. Deployed version 6 at 100%, set
  `TURSO_ATLAS_TOKEN` to the **shard write** token
  (`turso.atlas-core-internal-fleet-repos-01-token`, by name), deployed
  version 7 (same code + corrected secret) at 100% — all via `cf`.
- Direct-path proof: `POST /embed` (`space=bge-m3`, `cache:false`) wrote a
  fresh row into `router_embeds` inside the fleet-repos-01 shard;
  `GET /cache` reports `"atlas_store":"turso shard"`; `embeds_stored` +1.
- Drain (`scripts/atlas/enrichment/drain_embed_store.py`): queue depth
  **1 → 0**, 1 record upserted (`embed-store:bge-m3:de35c6a8…`), read back
  in `router_embeds`, KV key deleted. Rerun: 0 drained, depth 0,
  `router_embeds` 2 rows — idempotent no-op.
- Residual: `router_embeds` now holds 2 rows (the drain record + the
  direct-path probe). No text beyond allowed tiers was moved; blocked
  tiers keep hash+vector only, as stored.

## (b) bge-m3 bounded batch

- Route `cf ai run @cf/baai/bge-m3` with
  `cloudflare.api-token-account-wide`; script
  `scripts/atlas/enrichment/bge_m3_backfill.py --batch
--neuron-budget 235 --batch-size 32`.
- Budget accounting: bge-m3 had already used **2,754.4 of the 3,000/day
  cap** earlier today (cycle 1), leaving 245.6; the run reserved 235 and
  stopped on the pre-flight estimate before the 4th 32-text call.
- Result: **128 chunks embedded, 225.3 Neurons** (media-01), 4 calls
  (53.7 + 59.5 + 54.0 + 58.1). Day total for bge-m3: 2,754.4 + 225.3 =
  **2,979.7 ≤ 3,000**. Account-wide free allocation used today ≈ 6,957
  of 10,000 (other lanes run concurrently; no spill to paid).
- Every batch read back before it counted: rows present,
  `length(vec)=4096` (f32[1024] LE). No write went to
  `vec_snowflake_m_v2_768_f32`; no manifest key changed.

## Census after (independent read-back, 29 shards)

| space         | rows                      | eligible | coverage                | bad dim | orphans |
| ------------- | ------------------------- | -------- | ----------------------- | ------- | ------- |
| Snowflake 768 | 531,522 of 532,139 chunks | —        | **99.884%** (unchanged) | 0       | 0       |
| bge-m3 1024   | **2,453**                 | 524,360  | 0.468%                  | **0**   | **0**   |

bge-m3 eligible done 2,453 / 524,360, remaining **521,907**. The +128
is exactly the batch above; the Snowflake row count did not move, so no
bge vector leaked into the production-space table. `media-01` is now
303/1,583 eligible (175 pre-existing + 128 this run).

Spend, from the Cloudflare GraphQL `aiInferenceAdaptiveGroups`
(`date=2027-01-02`): `@cf/baai/bge-m3` **2,979.7 Neurons** / 106 calls /
2,772,876 input tokens. Account-wide total **7,389.2 / 10,000** (other
enrichment lanes run concurrently); $0 incurred.

## Files

- `scripts/atlas/enrichment/bge_m3_backfill.py` — census + bounded,
  anti-join-resumable batch (budget pre-flight from measured
  Neurons/token, per-shard write token by name, read-back per batch).
- `scripts/atlas/enrichment/drain_embed_store.py` — idempotent KV →
  `router_embeds` drain (validate, upsert, read back, then delete).
- `scripts/atlas/enrichment/test_bge_m3_backfill.py`,
  `scripts/atlas/enrichment/test_drain_embed_store.py` — oracle tests
  (struct.pack, SQLite anti-join/upsert, shard map).
- `pkgs/ai-router/README.md` — names the required shard write token and
  the drain tool.
