# Atlas neuron allocation re-cut (cycle-3 lane 8/8, #37138)

2027-01-02. $0, no GCP/Gemini. Secrets by name only.

## Audit finding

Scheduled Workers AI caps summed past the 10,000 Neurons/day free
allocation: classification 300/run hourly = 7,200/day (raised from
2-hourly after the cycle-2 reconciliation), summaries 1,000/run x4
= 4,000/day, tagging 1,000/run x4 = 4,000/day (added after cycle 2)
— **15,200/day total**. Code defaults were worse (enrich 2,000,
summaries 8,000, tagging 1,000 per run), so a manual run could eat
most of a day alone. Ingestion (hourly), dedup (6-hourly) and
entity linking (6-hourly) call no model: 0 neurons. Embeddings
(bge-m3) has no hosted loop; its backfill script is not in the repo
and its suggested 8,000/day budget would break the allocation.

## Re-cut allocation (enforced)

| Lane                   | Neurons/day         | Enforcement                                                           |
| ---------------------- | ------------------- | --------------------------------------------------------------------- |
| embeddings             | 3,000               | documented slice; any backfill/workflow passes `--neuron-budget 3000` |
| summaries              | 2,500               | workflow 625/run x4 + `summaries.py` default 625                      |
| tagging                | 1,500               | workflow 375/run x4, 50 jobs + `tagging.py` default 375               |
| classification         | 1,000               | workflow 41/run hourly = 984, 25 jobs + `enrich.py` default 41        |
| quality/audit          | 500                 | reserved; `audit.py`/spot-check deterministic, spend 0 today          |
| reserve                | 1,500               | unallocated (reranking, manual, bursts)                               |
| ingestion/dedup/entity | 0                   | no model calls                                                        |
| **total**              | **9,984 <= 10,000** |                                                                       |

Registry: `doc/fleet-schedule-registry.md` (Atlas paragraph).

## Actual usage today (2027-01-02, vs 10,000 cap)

Lane-reported actuals/estimates, summed: embeddings ~2,500 est
(2,150 chunks, lane 5), summaries 1,032.15 actual (500 batch) +
197.99 actual (hosted run 53278850654) = ~1,230, tagging ~789 est
(100 submitted), classification 147+300+299 = 746 est (hosted runs
53286181078/53286459188/53286831822), quality/dedup/entity/
ingestion 0. **Total ~5,265 of 10,000 (53%)** — inside the cap
today only because lanes ran bounded batches, not at scheduled
caps. AI-router `/usage` (enrichment bearer by name) shows only
router-routed calls: 14 Workers AI calls, $0.00003 est — direct
cf-CLI lanes are not metered there. Account-wide neuron total is
not exposed by the available Cloudflare API routes (no
`/ai/usage`-style endpoint; GraphQL dataset not present), so the
lane sum is the verified figure and search/reranker burn outside
these lanes is uncounted — the 1,500 reserve covers it.

## Quality deltas vs lane-8 baseline (same day)

| Enrichment             | Baseline                    | Now                                                               |
| ---------------------- | --------------------------- | ----------------------------------------------------------------- |
| summaries              | 0                           | 600 chunks (0.1124% of eligible)                                  |
| tags                   | 0 (no table)                | 109,402 sessions stamped, 89.2% non-empty; +98 Clef-tagged chunks |
| entity linking         | 0.019%                      | 100% eligible, 673,641 links, 49,421 entities                     |
| dedup                  | 0                           | 130 merge_link / 7,403 queue_review, 55,000 stamped               |
| classification empties | topics 284, projects 10,060 | topics 183, projects 7,264; +387 Clef-classified, 334 in review   |
| embeddings Snowflake   | 98.15%                      | 100% (531,522/531,522)                                            |
| embeddings bge-m3      | 0                           | 2,150 (0.4105% eligible)                                          |
| ingestion              | static 2026-12-29           | +53,250 messages canonical; hosted hourly loop live               |
| sensitivity violations | 0                           | 0 (audit step in loops)                                           |

Defects from baseline still open: #37148 (classification
quality/confidence/stamps), #37149 (serving gap/manifest/
replication), #37150 (zero-coverage enrichments — now partially
closed by the deltas above; entity ledger done). Cap overcommit
(15,200 > 10,000) fixed by this re-cut; no separate defect filed
because the fix lands in the same pass.
