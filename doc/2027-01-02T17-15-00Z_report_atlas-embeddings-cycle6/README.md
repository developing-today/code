# Atlas embeddings lane 5/8 — cycle 6 (#37138)

2027-01-02. $0 spend, 0 neurons for Snowflake (local ONNX); no
GCP/Gemini. Secrets by name only; counts-only output.

## Snowflake 768d — kept at 100%

Pinned `Snowflake/snowflake-arctic-embed-m-v2.0@95c2741…`, 768d.

- Scheduler-fired run 53326854335 (2027-01-02T16:45:35Z, actor
  `developing-today-fleet[bot]`): embedded 27, census after
  150,151/150,151 = 100.0%, vec_pending 0, vec_done 8,910.
- Ingestion run 53328610128 (17:00:28Z, fleet bot) then landed
  90 new chunks (vec_pending 90); sibling ingestion added 11 more
  during the drain.
- Cycle-6 dispatch run 53328901929 (max 2,000): embedded **101**;
  all 28 internal shards missing 0 in the pass; census after
  **150,252/150,252 = 100.0%, missing 0, vec_pending 0,
  bad_dim 0, orphans 0, missing_refused 0, vec_done 9,011**.
  Neurons 0, spend_usd 0.

## Hourly backfill loop — scheduled firing verified

GitHub `schedule` events still shed repo-wide (#37326/#37340,
both closed): atlas-embeddings has 0 schedule-event runs ever;
its `22,52 * * * *` cron is fallback only. The primary trigger —
the fleet-hosted Cloudflare cron scheduler
(`pkgs/fleet/hosted-worker/src/atlas-scheduler.ts`, 5-min tick,
60-min embeddings interval) — is now proven firing: at
16:45:29–16:46:01Z the fleet bot dispatched all seven atlas
loops (adoption proof), embeddings 53326854335 success, and
ingestion again at 17:00:28Z (30-min interval). Next embeddings
dispatch is due ~60 min after the 17:02:43Z manual run. Freshness
is read from census vec_pending, not the cron declaration.

## bge-m3 shadow — no batch, slice exhausted

Fresh GraphQL `aiInferenceAdaptiveGroups` census
(2027-01-02T00:00–17:03Z): account **8,410.9/10,000** neurons;
bge-m3 **2,979.7** (clef-flash 3,461.7, granite-micro 1,874.6,
bge-small 94.8). That is 20.3 neurons under the old 3,000/day
slice and over the re-cut 1,000/day slice enforced in
`scripts/atlas/enrichment/bge_m3_backfill.py`
(`MAX_NEURON_BUDGET = 1000`, metric census F) — no batch this
cycle, nothing spent. Shadow unchanged at 2,453/524,360 eligible
(cycle-3 census) until the daily reset; tomorrow's advance is
bounded by the 1,000/day slice (~570 chunks/day), not 3,000.
