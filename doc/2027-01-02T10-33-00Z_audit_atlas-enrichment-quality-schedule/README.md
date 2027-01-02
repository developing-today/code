# Atlas enrichment quality/audit + scheduling registry (lane 8/8, #37138)

2027-01-02. $0/free only, no GCP/Gemini. Counts only; secrets by name.
Audit tool: `scripts/atlas/enrichment/audit.py` (read-only; exit 1 on
any sensitivity violation). It now runs as the last step of both
hosted loops, so coverage/violations/stale stamps are read back on
every scheduled run, not just in this record.

## Live audit (2027-01-02 ~10:33 UTC, read back from Turso)

Canonical internal content store (`atlas-core-internal-content`):
540,699 chunks — 533,758 `personal` (eligible), 6,941 `local-only`
(never hosted), 0 `shareable`, 0 unknown/NULL.

| Lane                                                   | Stamped                                                                                   | Eligible                  | Coverage                              | Violations                             | Stale                      |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------- | ------------------------- | ------------------------------------- | -------------------------------------- | -------------------------- |
| entity linking (`entity_link_state`)                   | 533,758 chunks, 673,641 links, 49,421 entities                                            | 533,758                   | **100.0000%**                         | 0                                      | 0 (all stamped 2027-01-02) |
| tagging (`enrichment_tags`, deterministic-keyword-v1)  | 109,402 sessions                                                                          | 109,402 labelled sessions | **100%** of sessions                  | n/a (in-place, no egress)              | 0                          |
| classify-enrich (empty-label fill)                     | empty topics 183, empty projects 7,264 remain                                             | 109,402 sessions          | 99.83% topics, 93.36% projects filled | 0 (internal stores only)               | —                          |
| summaries (`task='summary'`, granite-4.0-h-micro)      | 600                                                                                       | 533,758                   | **0.1124%** (533,158 unstamped)       | **0**                                  | 0 version, 0 age           |
| classify (`task='clef_classify'`, Clef-flash)          | 0 in content store; 18 `task='tagging'` Clef-flash records appeared live during the audit | 533,758                   | **~0%**                               | **0**                                  | 0                          |
| dedup (`atlas_dedup_decisions`)                        | 5,330 decisions (94 merge_link, 5,236 queue_review)                                       | candidate pairs only      | n/a                                   | 0 (local-only skipped)                 | —                          |
| embeddings Snowflake (production space, lane 5 census) | 531,522                                                                                   | 531,522 chunks, 29 shards | **100.0000%**                         | 0                                      | 0                          |
| embeddings bge-m3 (second space, lane 5)               | 2,150                                                                                     | 523,743 eligible          | 0.4105%                               | 0 (local-only/secret-bearing excluded) | 0                          |

Scan shards audited directly: fleet-repos-01/02/03 hold 423,724
chunks (421,373 eligible, 2,351 local-only), **zero**
`enrichment_records` — the classify loop as originally merged
(PR #37143) had never stamped anything and could not have: its
Turso token name (`turso.atlas-rw-token`) returns 404 on those
shards and its Cloudflare token name
(`cloudflare.api-token-ai-inference`) is revoked/absent (the
summaries lane's grant comment already recorded this). Orphan
stamps: 0. Ledger: 60 rows, 461 estimated neurons in 24 h.

## Fixes landed with this record

1. **Classify loop unblocked** (landed on main during this lane,
   verified by this audit): per-shard Turso token names for
   fleet-repos-01..03 plus the verified Cloudflare token name
   `cloudflare.api-token-web-search`, 2-hourly, review queue for
   low-confidence/sensitivity-raise answers. This lane's audit
   step now gates it.
2. **Schedule map, staggered, free-tier coherent** (registry:
   `doc/fleet-schedule-registry.md`):

   | Loop                                          | Cron (UTC)     | Cap/run                          | Neurons/day                  |
   | --------------------------------------------- | -------------- | -------------------------------- | ---------------------------- |
   | atlas-enrichment (classify)                   | `37 */2`       | 300 neurons, 100 jobs            | 3,600                        |
   | atlas-summaries                               | `7 3,9,15,21`  | 1,000 reserved neurons, 250 jobs | 4,000                        |
   | atlas-entity-linking (deterministic)          | `47 1,7,13,19` | —                                | 0                            |
   | Worker retention                              | `17 */6`       | —                                | 0                            |
   | reserve (reranker, manual, embeddings bursts) | —              | —                                | 2,400                        |
   | **total**                                     |                |                                  | **10,000 = free allocation** |

   Before: caps summed past the allocation (classify alone
   800/run × 12 = 9,600/day; summaries 6,000/run × 4 =
   24,000/day), summaries fired 10 minutes after classify, and
   entity linking shared the retention cron's exact slot.
   Observed burn: summaries ≈1.98 actual neurons/job (198/100,
   run 53278850654), so the reserved-neuron cap binds first —
   throughput at the allocation is ≈780 summaries/day and
   ≤1,200 classify/day.
   Deterministic lanes carry the coverage; hosted lanes are the
   long tail by design at $0.

3. **Sensitivity allowlists**: the held Gemini runner
   (`enrich_batch.py`, still unwired per Drew's hold) and the
   dedup scorer previously skipped only named secret tiers —
   `excluded_personal_life` and unknown/NULL sensitivity would
   have been processed. Both now allowlist
   {shareable, personal, public, internal}.
4. **Audit step in both workflows** + `test_audit.py` oracles.

## Per-lane totals template (dashboard query)

`audit.py` prints one JSON object per shard plus totals; the
report table above is its output joined with lane censuses. To
reproduce the headline numbers without the tool, per store:

```sql
SELECT sensitivity, COUNT(*) FROM chunks GROUP BY sensitivity;
SELECT task, COUNT(*), COUNT(DISTINCT content_hash),
       MIN(created_at), MAX(created_at)
FROM enrichment_records GROUP BY task;
-- violations (must be 0):
SELECT COUNT(*) FROM enrichment_records e
LEFT JOIN chunks c ON c.content_hash = e.content_hash
WHERE e.sensitivity NOT IN ('shareable','personal','public','internal')
   OR (c.content_hash IS NOT NULL
       AND (c.sensitivity NOT IN ('shareable','personal','public','internal')
            OR c.sensitivity IS NULL));
SELECT COUNT(*) FROM entity_link_state;          -- entity stamped
SELECT COUNT(DISTINCT session_id) FROM enrichment_tags;
SELECT decision, COUNT(*) FROM atlas_dedup_decisions GROUP BY decision;
SELECT COUNT(*), SUM(topics IN ('','[]')), SUM(projects IN ('','[]'))
FROM session_labels;
```

## Gaps (named, not hidden)

- **Most deterministic lanes have no schedule.** Entity linking
  is scheduled hosted (`atlas-entity-linking.yml`); dedup,
  tagging, classify-enrich, and the ingest source audit run as
  operator/lane batches resolving fleet-secret names; none is on
  Actions OIDC or any registry surface. Entity/tagging are at
  100% today, but new ingestion (#35226) will unstamped-drift
  them until a hosted or cron loop owns each. Scheduling them is
  the next integration step; each needs an env-token path plus a
  secrets-door grant (or a Muse-cron row) in the same pass as
  its registry row.
- **Embeddings bge-m3 has no schedule** and its suggested
  8,000 neurons/day would break the allocation above. It must
  draw from the 2,400/day reserve (≈521,593 chunks × ~1.16
  neurons ≈ 250 days at reserve rate) or the allocations must be
  re-cut when it is scheduled. A scoped Workers AI token should
  be re-minted (lane 5: the ai-inference token is revoked; the
  loops currently share the web-search token name).
- **Ingestion freshness** still waits on #35226; enrichment
  coverage denominators are the 2026-12-29 corpus until then.
- **Summaries/classify coverage is ~0.1% / ~0%** — correct and
  violation-free, but at free-tier allocation these are
  multi-hundred-day backfills. Any acceleration is a spend or
  reallocation decision, not a scheduling tweak.
- Partial sparse-checkout scratch from this lane
  (`~/workspace/atlas-audit-wt`, 1.1 GB, unregistered) was left
  for the parent seat to trash; the worktree used is
  `~/workspace/atlas-audit2-wt`.
