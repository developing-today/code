# Atlas embeddings lane 5/8 — cycle 4 (#37138, #37288)

2027-01-02 (CST). $0 spend: local ONNX Snowflake only for the serving
space; no GCP, no Gemini, no Workers AI neurons for Snowflake.
Secrets by name only; counts-only output; secret text never read.

## Result

Snowflake 768d coverage is back to **100%** and cannot drift silently:
a hosted hourly backfill loop now embeds whatever ingestion lands.

| census (29 shards, counts only) | chunks  | vec         | missing | vec_pending | bad dim | orphans |
| ------------------------------- | ------- | ----------- | ------- | ----------- | ------- | ------- |
| before (13:42 UTC)              | 540,007 | 531,618     | 8,389   | 8,389       | 0       | 0       |
| after (16:10 UTC)               | 540,007 | **540,007** | **0**   | **0**       | 0       | 0       |

All 8,389 missing were in `atlas-core-internal-fleet-repos-03`, all
`personal` (eligible), 0 refused. The 617 from #37288 had grown to
8,425 vec_pending by cycle start (ingestion kept landing); 8,485
ledger rows are now `vec_done` (96 embedded locally on the seat,
3,062 by hosted dispatch run 53305013355, 5,327 by run 53315269725).

## What landed

- `scripts/atlas/enrichment/snowflake_backfill.py` (PR #37343,
  #37348, #37419): census + bounded run; anti-join lease
  (`chunks.id` vs `vec_snowflake_m_v2_768_f32`, oldest first,
  resumable); pinned snapshot `95c2741…` SHA-256-verified;
  onnxruntime 1.31.1 + tokenizers 0.23.3 (Gate A fixture versions —
  verified **bit-identical, maxdelta 0.0**, on all 6 text probes;
  ORT 1.23.2 gave ~1e-7 deltas and was rejected); prompt-free,
  no truncation, CLS + L2, f32[768] LE; length-sorted
  16k-padded-token batch groups; per-batch read-back;
  `ingest_ledger` flips `vec_pending -> vec_done`. Sensitivity:
  personal/shareable only; refused tiers counted, never fetched;
  secret shard never leased. Tests 8/8.
- `.github/workflows/atlas-embeddings.yml`: hourly `52 * * * *`
  (after ingestion), 2,000 chunks/run scheduled, dispatch cap for
  drains, model snapshot cached, Turso platform token via OIDC
  secrets-door grant (added in `secrets-door.ts`, deploy verified),
  per-shard write tokens minted at runtime and refreshed at 30 min
  (first drain died HTTP 401 at +60 min on the 1h minted-token
  expiry; fixed in #37419, second dispatch completed success).
- Schedule registry: Snowflake backfill row (0 neurons) + registry
  entry. The bge-m3 shadow slice (3,000/day) is unchanged.

First scheduled (non-dispatch) run had not yet fired at report time;
the workflow is active and two dispatches proved the hosted path end
to end (grant, token, census, embed, read-back). At ~50–90
chunks/min hosted, the 2,000/run hourly cap covers ingestion's
observed trickle with wide margin; a backlog drains via dispatch.

## bge-m3 shadow

Fresh neuron census (GraphQL `aiInferenceAdaptiveGroups`,
2027-01-02): account total **7,540.7 / 10,000**; bge-m3
**2,979.7 / 3,000** slice — 20.3 neurons of slice headroom, so no
bge-m3 batch this cycle (a bounded attempt timed out in the
all-shard scan before leasing; nothing spent). Shadow stays at
2,453 / 524,360 eligible (cycle-3 census) until the daily reset.
