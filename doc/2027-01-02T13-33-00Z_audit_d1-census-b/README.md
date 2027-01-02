# D1 census B — rows read / written / storage (2027-01-02)

Measured 2027-01-02 ~13:33Z via Cloudflare GraphQL analytics
(`d1AnalyticsAdaptiveGroups`, `d1QueriesAdaptiveGroups`) + `cf d1 list`
(wrangler banned; token by secret name only). Context: PR #37271
(indexes + gateway read cache, deployed) and PR #37273 (aggregator
watermark, merged, **not deployed**) already landed. Workers Paid
allowances: 25B rows read/mo (~833M/day), 50M rows written/mo
(~1.67M/day), 5 GB storage.

## Live numbers

- Post-fix pace (12:00Z hour): reads ~137M/day (16% allowance) —
  fleet-queue 1.85M/h, fleet-platform 3.80M/h, everything else <1%.
  24h totals are higher (queue 342M, platform 273M) because they
  include pre-fix hours and the one-off index builds (1.79M queue +
  0.68M platform rows written in the 11:00Z hour).
- Writes pace ~1.0–1.3M/day (59–79% allowance), ~all fleet-queue:
  43.7k rows written in the 12:00Z hour. Top shapes (2h):
  `events` insert 37.3k rW (6.9 rW/insert = table + 5 indexes +
  trigger), `github_webhook_deliveries` insert+status-update 27.3k,
  `github_mirror_check_summaries` 10.6k, `task_deps` insert-select
  6.7k, `agent_watermarks` upsert 4.7k, `github_mirror_meta` upsert
  3.5k, placement rotation touch 2.8k.
- Storage 3.06 GB / 5 GB: fleet-platform 1019 MB, fleet-queue
  983 MB, fleet-queue-backup 749 MB, webhook-gateway 258 MB, rest
  ~50 MB. Queue DB: 65 tables / 94 indexes; platform: 95 / 81.
  Row counts: events 800k (since 2026-12-03), tasks 26.7k,
  placement_claims 6,485 (6,465 terminal), github_webhook_deliveries
  203k, github_issue_history 119k, agg_usage_snapshots 21.3k (since
  2026-10-20), ainventory_sheet_rows 85.5k / 20 import batches,
  ci_events 151k.
- fleet-queue-backup: no writes since 2026-12-28. Its last daily
  D1→D1 copy cost 5.6M rows written + ~24M rows read per run —
  re-enabling it as-is would alone be ~336% of the daily write
  allowance. Do not re-enable; export to R2 instead, and the stale
  749 MB copy (15% of storage) can then go.

## Ranked methods (savings / effort / risk)

### Reads

1. **Deploy the merged aggregator watermark** (#37273): kills the
   `agg_usage_snapshots` full scan, still 7.87M rows/2h ≈ 94M/day —
   69% of current read pace. Effort: aggregator restart/deploy only.
   Not done here (no auto-deploy route found; same gate as #37273).
2. **Gateway read-cache the placement age sample** (applied here):
   `SELECT state, created_at FROM placement_claims LIMIT ?` scans all
   6,485 claims ~every 15s for statistics only — 3.01M rows/2h.
   60s TTL ⇒ ~27M rows/day saved. Zero semantic risk (no decision
   reads it). Retention of terminal claims (below) is the structural
   fix; an in-SQL GROUP BY does **not** help — D1 counts scanned
   index entries either way.
3. **ainventory json_extract union** (applied here, deploy-gated with
   #1): json_each expansion read 2.68M rows/2h ≈ 32M/day at
   ~89k/call despite the new index, because D1 counts expanded JSON
   rows. Extracting only the 11 validated cells per sheet cuts
   per-call rows to the matched sheet rows. Gateway cache rule
   extended to the new shape.
4. Point-query/index the rest: already done by #37271 — verified
   live, e.g. confirmed-claims list is now 13 rows/read (the 1,911
   rows/call in the 2h window is pre-fix history). Remaining shapes
   are ≤3.5M rows/day each (events kind-count watermark poll 3.5M,
   github-ci pragma probe 3.1M despite 60s gateway cache — in-isolate
   memoization is the known next step, needs a test-reset seam).
5. Counter tables maintained by triggers for aggregate polls:
   correct long-term shape for tasks/placement aggregates, but
   writes +1 per transition and real complexity — only if read pace
   climbs back over ~40% allowance.

### Writes

1. **Never re-enable D1→D1 backup copy** (above): avoids +5.6M/day.
2. **Throttle per-webhook stamp writes to 60s** (applied here):
   `agent_watermarks` dirty stamp + `github_mirror_meta` stamp were
   rewritten per delivery (8.2k writes/2h combined); both are
   signal/display only. Saves up to ~90k rows/day (~7% of writes).
3. **Drop a redundant `events` index**: 5 indexes ⇒ 6.9 rW/insert;
   each index dropped saves ~64k rW/day + storage. Candidates
   `events_created` vs `events_kind_ts` need a query-shape audit
   first — proposed, not applied blind.
4. Batching / multi-row inserts: **no rows-written saving** (D1
   counts rows, not statements) — only request/CPU. Do not pursue
   for this meter. Same for `RETURNING`-free updates.
5. Webhook deliveries insert-`processing`-then-update (27k rW/2h):
   writing final status in one insert halves it, but the processing
   row is the dedupe/audit record — needs handler-semantics review.
   Proposed.
6. Placement rotation touch (2.8k rW/2h): replace `updated_at`
   rotation with a cursor watermark. Proposed (fairness semantics).

### Storage

1. fleet-queue-backup stale copy: −749 MB once R2 export replaces it.
2. Retention/compaction (proposed, needs owner-visible policy):
   terminal placement_claims >7d (−~6.4k rows, also shrinks read #2
   to ~20 rows/poll), events >30d, github_webhook_deliveries +
   github_issue_history archival, agg_usage_snapshots downsample
   (21k rows since Oct, growing ~350/day), ainventory keep latest
   import batch only (−~81k of 85.5k rows), ci_events prune (a
   retention test already exists), webhook-gateway deliveries
   (258 MB; payload retention index exists, table itself grows).
   Deletes cost rows-written once; batch them off-peak and VACUUM
   is not available on D1 — space returns via page reuse, file_size
   shrinks only on export/import, so retention mainly caps growth
   and scan cost, not instant GB.
3. Index count is storage too: 94 + 81 indexes across the two big
   DBs; the events-index audit (writes #3) doubles as storage work.

## Applied in this PR

- d1-gateway read-cache: `placement-claim-age-sample` rule (60s) +
  ainventory rule extended to the json_extract shape. Auto-deploys
  on merge (`d1-gateway-deploy.yml`).
- github-ci: 60s throttle on dirty-watermark and mirror-meta stamps.
  Auto-deploys on merge (`github-ci-worker-deploy.yml`).
- aggregator: `aaNumericInputsSql` json_extract union (exact cell
  multiset preserved, incl. missing vs JSON-null). Takes effect on
  next aggregator deploy, same gate as the #37273 watermark.

Expected after deploys: reads ~137M → ~110M/day immediately
(gateway), → ~15–25M/day once the aggregator deploys (watermark +
ainventory); writes −~90k/day. Re-measure after 24h at normal fleet
activity against #36376's <40%-of-quota target.
