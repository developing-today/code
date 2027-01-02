# Cloudflare stack reduction audit — 2027-01-02

Issue: developing-today/code#37270. Drew's daily-usage readout:
Workers requests 486% of daily allowance (1.62M), CPU 236%, DO
requests 134%, KV reads 107%, R2 Class A 101%, D1 rows read 79%
(658M/day), AI neurons 67%; projected ~$23/mo. d1-gateway excluded
(separate lane).

Measured via Cloudflare GraphQL analytics, 2027-01-02 ~11:39Z
(token by name: `cloudflare.api-token-day-to-day`, via cf-authed).

## Top consumers

Workers requests, 1d: d1-gateway 934k (excluded), nix-cache 327k,
id-launchpad 177k, github-ci 59k (531k subrequests), fleet-hosted
34k, desktop-commander 15k, message-bridge 12k,
developing-today-backup 12k, drive-door 9.5k, decision-events 8.8k.
CPU p50 highest among volume workers: github-ci 3.4ms, drive-door
2.4ms (p99 96ms), fleet-hosted 1.9ms.

KV reads, 7d: INDEX (nix-cache) 1.084M, fleet-hosted-secrets 180k,
desktop-commander-oauth 162k, GHB_EVENTS 103k (+74k writes, +74k
deletes). Bulk KV reads are billed per key.

D1 rows read, 7d: fleet-queue 1.72B (5.14M read queries),
fleet-platform 1.04B (327k queries, ~3.2k rows/query),
fleet-queue-backup 28.5M, webhook-gateway 2.0M, decision-events
0.90M; nix-cache-db 800k read queries but only 57k rows (misses).
Top queries, 1d: `agg_usage_snapshots` full scan 221M rows
(10,401 calls, ~21k rows/call); tasks eligible-id scan 79M,
tasks status aggregate 72M, tasks queue/status group 49M (26.7k
tasks, 23.8k done — aggregates scan every row despite indexes);
ainventory sheet json_each 40M; events kind count 23M;
placement_claims scans ~63M combined.

R2, 7d: nix-cache-nars GetObject 262k (Class B), HeadObject 13k,
PutObject 8k (A); fleet-git-rehost UploadPart 55k (A),
HeadObject 12k; supabase-backups ListObjects 34k (A), GetObject
20k, PutObject 19k (A), DeleteObject 5.4k (A);
webhook-gateway-payloads Put/Get ~4.7k each.

Durable Objects, 7d: message-bridge 62k requests, id-launchpad
45k, decision-events 41k, pm-console-edge 19k, id-hosted-worker
13k, pm-notify 11k. Wall time dominated by pm-console-edge and
id-launchpad (long-lived connections).

Cron triggers are not the driver (max */5 = 288/day/worker);
volume is client polling and substituter/webhook traffic.

## Fixes landed in this pass

1. pm-stack aggregator: dashboard snapshot refresh is incremental
   (48h-overlap watermark range query merged by snapshot key)
   instead of a full `agg_usage_snapshots` scan per 20s cache
   expiry. Expected: most of 221M D1 rows/day removed.
2. nix-cache (own repo): Cache API + Cache-Control on narinfo
   (s-maxage=3600), nar (immutable, 1y), nix-cache-info (1d);
   404 negative cache s-maxage=60 with upload purge; HEAD nar via
   R2 head(). Expected: most of 155k KV reads/day, 114k D1 read
   queries/day and 37k R2 GetObject/day on cache hits.
3. fleet-hosted secrets sync-managed: SHA-256 hash manifest (v2),
   repeat sync reads only the manifest; unchanged manifest not
   rewritten. Expected: ~180k KV reads/7d -> ~1 read per sync.
4. developing-today-backup: event JSON in KV list metadata;
   /queue needs zero KV reads (legacy keys fall back to bulk get).
   Expected: ~103k KV reads/7d removed.
5. desktop-commander: machine-bearer check before OAuth KV lookup
   (was a billed KV miss per machine request) + 60s in-isolate
   positive access-token cache. Expected: most of 162k KV
   reads/7d removed.

## Not in this pass

- tasks/placement_claims/events aggregate scans (~250M D1
  rows/day): need partial covering indexes or maintained counters
  in the fleet-queue lane; indexes already exist and aggregates
  still scan all rows.
- id-launchpad 177k req/day + DO wall time; github-ci 531k
  subrequests/day; drive-door CPU; message-bridge/decision-events
  DO per request.
- R2 Class A: fleet-git-rehost multipart part size and
  supabase-backups list callers (restic/rclone-shaped).
- Worker request count itself only falls with a zone cache rule
  in front of nix-cache (Cache-Control now permits it) or client
  polling backoff; Cache API hits still invoke the Worker.
