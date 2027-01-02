# KV census C — read/write/delete/list/storage, 2027-01-02

Refs #37270. Independent pass after the deployed fixes in #37273
(secrets hash manifest, GHB metadata, desktop token cache) and
nix-cache#37 (edge/negative cache). Live numbers: Cloudflare
GraphQL `kvOperationsAdaptiveGroups` / `kvStorageAdaptiveGroups`,
2027-01-02 ~13:33Z, token by name
`cloudflare.api-token-day-to-day` via cf-authed; namespace list via
`cf kv namespaces list`. Allowances (Paid): reads 10M/mo, writes /
deletes / lists 1M/mo each, storage 1 GB. KV bills every get —
`cacheTtl` is edge-cache latency/consistency only — and bulk gets
bill per key; misses bill too.

## Live, 7d (reads / writes / deletes / lists; storage)

| namespace                | read      | write  | delete | list | storage                                |
| ------------------------ | --------- | ------ | ------ | ---- | -------------------------------------- |
| INDEX (nix-cache)        | 1,028,699 | 8,108  | —      | 55   | 0.89 MB / 916 keys                     |
| fleet-hosted-secrets     | 179,757   | 340    | 6      | 54   | 0.14 MB / 315                          |
| desktop-commander-oauth  | 162,498   | 400    | 200    | 12   | 15 KB / 45                             |
| GHB_EVENTS               | 101,618   | 73,664 | 74,397 | 730  | 9.6 MB peak / 25,635 peak; 0.21 MB now |
| mcpx-oauth               | 1,642     | 209    | 45     | 19   | 0.13 MB / 125                          |
| fleet-hosted-feed        | 672       | 1,771  | —      | —    | 0.41 MB / 1                            |
| ai-router-meter          | 559       | 147    | —      | 9    | 0 (TTL'd)                              |
| SINK_LOG                 | 169       | 4,633  | —      | 1    | **116.8 MB / 323,864 keys**            |
| pm-search-drive-listings | 2         | 22     | —      | —    | 3.9 MB / 1                             |
| CACHE (lab-ops-hub)      | —         | 7      | —      | —    | 1 KB / 1                               |

Totals 7d: reads 1.476M (~211k/day, mostly pre-fix), writes
89.3k, deletes 74.6k, lists 880, storage ~121 MB (0.12 GB).
Post-deploy hours (fixes landed ~11:48–11:53Z): GHB reads
1,099/h → 91/h → ~0; desktop 569/h → 320/h → 124/h; INDEX
20,485 in the 12:00Z deploy hour → 673 in 13:00Z (partial).
Secrets did **not** fall: 1,078/h → 2,143 in 13:00Z (partial)
against 2,191 fleet-hosted requests — ~1 billed read per request.
The manifest fixed sync; per-request lookups are the residual.

## Ranked methods (savings / effort / risk)

1. **Secrets lookup in-isolate cache** — ~25–50k reads/day at
   stake, the largest controllable residual. 60s positive-only
   module cache in `KvSecretsStore` (store is per-request, so
   module-level), put/delete invalidate. Staleness ≤ KV's own 60s
   eventual window. **Landed in this PR.**
2. **INDEX residual** — verify a full day post-cache before more
   work; 13:00Z pace ≈ 15k/day vs 147k/day 7d average. Further
   levers all trade correctness: longer negative TTL delays
   just-uploaded paths in non-purged colos; longer narinfo
   s-maxage serves evicted paths. Zone cache rule (Cache-Control
   already permits) cuts Worker requests, not KV reads. **Watch.**
3. **GHB write+delete churn** — 10.5k/day each, ~32% of write and
   delete allowance pace. Inherent per-event queue semantics:
   delete is the ack; TTL-only redelivers. Coalescing/batch keys
   risk ordering/loss; D1 substitution moves cost to an already
   over-allowance meter. **No safe cut; leave.**
4. **SINK_LOG storage** — 97% of KV storage, no TTL, GET paid a
   read per listed key. 7-day `expirationTtl` + record in list
   metadata; legacy fallback get. Existing 323k keys have no TTL
   and deleting them bills 323k deletes (~$1.60, 32% of a month's
   delete allowance) to reclaim 0.12 GB inside allowance — not
   worth it; storage stops growing instead. **Landed in this PR.**
5. **Feed single-key rewrite** — 253 writes/day of a 413 KB value;
   sections carry a freshness `at:` heartbeat, so skip-if-unchanged
   would make the feed look stale. **Leave.**
6. **ai-router-meter** — 559 reads/day and new; `cache:gen:*` is
   2 gets per cacheable request, `pool:config`/`gpu:state` 1 each.
   In-isolate 30–60s cache is safe-shaped but saves <1k/day today.
   **Revisit if volume grows 10×.**
7. **mcpx-oauth / desktop residual** — auth records, TTLs already
   set, ≤1.6k reads/7d and falling. Caching auth state further
   risks revocation lag for ~nothing. **Leave.**
8. **Lists** — 880/7d total. Nothing to cut. **Leave.**
9. **D1/R2 substitution** — no namespace is genuinely better
   elsewhere: queue-like GHB needs ack deletes, secrets/feed are
   read-heavy small values (KV's shape), SINK_LOG is a test sink
   that should retire with the tunnel, not migrate. **No.**

## Landed in this PR

- `KvSecretsStore`: 60s in-isolate positive cache + oracle test
  counting billed gets (negatives uncached, put updates, delete
  evicts and skips the existence get).
- webhook-gateway-sink: arrival TTL + metadata, zero-read GET,
  oracle test counting KV ops. Reset stays one list page by
  design (see code comment).
