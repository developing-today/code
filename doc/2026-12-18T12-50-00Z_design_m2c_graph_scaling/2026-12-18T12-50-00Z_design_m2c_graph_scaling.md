# M2c Design: `id-launchpad` Public Graph Scaling, Large R2 Media, Read-Shards & Latency Benchmarks

**Date:** 2026-12-18T12:50:00Z (updated `2026-12-19T00:46Z` — Iteration 3 remediation)  
**Epic / Tracking:** `#27657`, `#27667` (coordination with `#27692`, `#27690`, `#27678`, `#27686`, `#27716`)  
**Baseline & Merge:** Branched from `5ae1f16047cc9c79e5584c77494a9dd9b61c156` (WIP checkpointed as `0ed127fd`); merged `origin/main` `a69ee4caee5cd759e195063e8cc72f0d41dff14b` (`894e27f3`), `origin/main` `2a9740cb` (`3ef8e17b`), and `origin/main` `7ef0c1a90cc68dc8e89daaad2ea2179a6adf557e`.  
**Owned Files:** `pkgs/id-explorer/src/graph.mjs`, `pkgs/id-explorer/src/save-objects.mjs`, `pkgs/id-explorer/test/measure-feeds.mjs`, `pkgs/id-explorer/test/graph-pbt-mbt.test.mjs`, `pkgs/id-explorer/test/graph-scale-bench.mjs`, `pkgs/id-explorer/test/graph-scale-miniflare.test.mjs`, `doc/README.md`, `doc/2026-12-18T12-50-00Z_design_m2c_graph_scaling/2026-12-18T12-50-00Z_design_m2c_graph_scaling.md`.

---

## 1. Request & Intent

Satisfy Milestone `M2c` (`A2-03`, `A2-04`, `A2-05`, `A2-07`, `A2-08`, `A2-09`, `A1-05`, `A1-09`, `QB-01`, `QB-03`, `QB-04`) under `#27657` and `#27667`:

1. Remove full-object Worker RAM buffering (`C1 = 128 MiB`), `8 MiB` pack / `250` object ingestion walls (`src/graph.mjs`), and `32 MiB` single-object private save caps (`src/save-objects.mjs`) by adding streaming chunked R2 manifests (`>= 1 GiB` capable), HTTP `206 Partial Content` byte-range reads (`Accept-Ranges: bytes`, `416` out-of-range), and resumable chunked uploads.
2. Support batched tiny-object ingestion (`> 250` objects per pack/batch, content deduplication, D1 `<= 100`-param bounded batches), 2-hop indexed graph traversal (`queryTwoHop` / `?hops=2`), and fix the `searchGraph` selective-room `LIMIT 100` FTS5 bug plus add keyset cursor pagination.
3. Harden `GRAPH_HISTORY` (`GRAPH_LOG_*`, 1–128 mirrors) and add horizontal `GRAPH_SHARDS` write/read partitioning with epoch fencing (`active | frozen | sealed`) and k-way sorted feed merging without modifying `src/public.ts` or breaking single-DB `readFeed(db, ...)` callers.
4. Fix `save-objects.mjs` permanent tombstone exhaustion at `MAX_OBJECTS = 65,536` (`save_usage.names`) via refcount/retired-safe tombstone compaction while preserving optimistic CAS (`409`), cross-device `reconcile()` grace windows, and existing `test/save-objects.test.mjs` contracts.
5. Produce real SQLite scale benchmarks, `>= 1 GiB` streaming & `65,536` churn benchmarks strictly separating `local_compute_us`, `sqlite_local_ms`, `miniflare_local_ms`, and modeled WAN RTT (`C26`), and file GitHub sub-issues for every measured ceiling or `>= 100 ms` path not already tracked.

---

## 2. Observed Baseline Bounds & Gaps (`5ae1f160` -> merged `a69ee4ca`)

| Surface & Location | Baseline Bound / Defect | Impact |
|---|---|---|
| `src/graph.mjs` (pre-M2c) | `MAX_PACK = 8 MiB`, `MAX_OBJECTS = 250`, full `arrayBuffer()` buffering | Cannot ingest `> 250` objects/call or stream `>= 128 MiB` without hitting Worker `C1` `128 MiB` RAM cap; `?blob=` returned `200` full body only (no `206 Range`). |
| `src/graph.mjs` (pre-M2c) | FTS5 inner subquery `LIMIT 100` ran before `AND e.room = ?` | Dropped valid room hits whenever `> 100` higher-BM25 matches existed in other rooms; no search pagination cursor. |
| `src/graph.mjs` (pre-M2c) | 1-hop `adjacencyQuery` only | No indexed 2-hop join or cycle-guarded pagination endpoint. |
| `src/graph.mjs` (pre-M2c) | `checkMirror` queried primary `events WHERE seq IN (?,?)` | Prevented pruning old events from primary D1 `GRAPH` below `10 GB` (`C15`) unless primary carries sealed boundary anchors. |
| `src/graph.mjs` (writes) | Single writable `env.GRAPH` D1 DB (`C15 = 10 GB`, `C16 = ~1k qps`) | No horizontal write sharding (`GRAPH_SHARDS`) across D1 databases or composite cross-shard feed cursors. |
| `src/save-objects.mjs` (pre-M2c) | `maxObject = 32 MiB`, `256 MiB/min` rate cap, `remove` never decremented `save_usage.names` (`65,536`) | Deleting `65,536` timestamped keys permanently bricked owner saves with `413`; no chunked `> 32 MiB` uploads or `206 Range`. |
| `src/public.ts:66-74,306` (read-only) | `admitGraph` `30/min` cap; strips `Range` & `If-Range` on signed-in requests | Tracked in `#27745`; M2c uses `?range=`/`?offset=&length=` & `c.range` fallbacks without editing `src/public.ts`. |
| `graph/pack.mjs:57` (read-only) | `file.size <= (1 << 30)` (1 GiB) on pack file descriptors | Tracked in `#27747`; large `>= 1 GiB` files use `id.blob/v1` / `id.file-tree/v1` chunk manifests. |

### Non-Duplication Note vs `origin/main` `doc/super/bench/`
Upstream `origin/main` already houses JS property/socket/weather benchmarks under `doc/super/bench/`:
- `compact-points.md` / `compact-points.mjs` (`S3.1`/`S3.2` 1M–10M–100M compact ID property index)
- `striped-points.md` / `striped-points.mjs` (`S3.3`–`S3.6` 10-shard striped ID properties)
- `ranked-socket.md` / `ranked-socket.mjs` (`S4.14` Ranked Rally WebSocket)
- `weather-review.md` / `weather-review.test.mjs` (`S9` atmosphere/audio/canvas review)

M2c intentionally avoids duplicating those suites and focuses strictly on `src/graph.mjs` R2 chunking & `206 Range`, `src/save-objects.mjs` chunked uploads & safe tombstone GC, `putChunkedPack`, `queryTwoHop`, FTS5 room filtering, multi-D1 `GRAPH_SHARDS` / `federatedFeed`, `test/measure-feeds.mjs`, and `test/graph-scale-bench.mjs`.

### Upstream `#27716` (`aecb195a`) `ownTarget()` / `feed=mine&target` Reconciliation
Merging `origin/main` (`a69ee4ca`) brought in `aecb195a` (`ownTarget()` in `src/graph.mjs`, plus `2b746e35` in `test/save-objects.test.mjs`). Auto-merge succeeded cleanly with zero text conflicts, and semantic inspection caught **three** real bugs when `ownTarget()` interacts with M2c's `GRAPH_SHARDS` `federatedFeed()`, all fixed on this branch and locked by a new regression test (`Regression #27716` in `test/graph-pbt-mbt.test.mjs`):
1. `federatedFeed()` allowed-parameter set omitted `if (feed === "mine") allowed.add("target");`, causing `400 Unexpected or duplicate feed parameter` under `GRAPH_SHARDS`.
2. `federatedFeed()` called `await init(shard.db)` even on scoped intersections, violating `aecb195a`'s invariant never to initialize/rebuild a large DB on `ownTarget()`.
3. `federatedFeed()` did not advance `nextWatermarks[shard.shardId]` to `ownTarget()`'s `scanned` cursor when all hits from a shard in its bounded 256-row window were consumed (which would stall pagination on sparse slices), AND unconditionally overwrote a caller-supplied `after=<N>` to `after=0` when `watermarks` was empty (fixed by guarding with `&& !sp.has("after")`).

Also aligned `test/graph-scale-miniflare.test.mjs` line 174 with upstream `2b746e35` by verifying the header-only `32 MiB + 1` early `413` refusal directly against `routeSaves()` (proving `request.bodyUsed === false`), eliminating the Miniflare/Undici early-response teardown race under CPU load.

And fixed `test/graph-scale-bench.mjs` line 670 (`--skip-media` churn mode) to call `storage.put("private-save-tenant", true)` after `sendSave({ op: "quota" })`, because `upload_init` (skipped by `--skip-media`) is otherwise what sets that marker before `sweepSaves()` runs.

---

## 3. Architecture & Implemented Surface

- **Large R2 Streaming & Verified Chunk Manifests (`src/graph.mjs`):** `blob_manifests`, `blob_chunks`, `graph_uploads`, `graph_upload_parts` (with `claim_id TEXT` and safe `PRAGMA table_info` `ALTER TABLE` migration), `graph_chunk_leases`, `graph_retired_chunks`, `archived_windows`, `graph_shard_epochs`; `putLargeGraphBlob` (`1 KiB..8 MiB` chunks, default `256 KiB`, `id.file-tree/v1` compatible, optional native multipart when `chunkBytes >= 5 MiB`, bounded concurrency `<= 4`, `blob_chunks` inserted before `blob_manifests`); `parseHttpRange` & `getGraphBlobRange` (RFC 9110 `206`/`416` incl. `length === 0 -> 416`, strict quoted `If-Range` incl. `?offset=&length=`, contiguous chunk coverage check, `>4 MiB` `putChunkedPack` `root_hash` lookup/dedupe, eager chunk-0 BLAKE3 verify fail-closed `503`); `?upload=init|part|status|complete|abort` (auth `401` before existence check, `?room=`/`body.room` match, strict integer `content-length` + `rawBytes.byteLength === len` on `init`/`part`, atomic conditional `INSERT ... SELECT ... WHERE` enforcing `MAX_PENDING_GRAPH_UPLOADS = 32` & `MAX_PENDING_GRAPH_BYTES = 4 GiB`, pre-put `graph_chunk_leases` keeping `graph_upload_parts` untouched until commit so failed attempts never clobber concurrent replacements, delete same-hash retries, or expose dangling `prevPart` refs, `claim_id`-tagged post-put upsert + safe `abort`/loser retirement, `blob_chunks` before conditional `commitBatch`, `>64`-part `expectedHash` rejection + pooled R2 `head()` check) + `cleanupExpiredUploads` (`DEFAULT_GRAPH_GC_GRACE_MS = 5 min` two-phase `graph_retired_chunks` with atomic `'deleting'` token fence; `op=abort` passes `{ graceMs: 0 }`; failed `bucket.delete` resets `'deleting' -> 'pending'`).
- **Tiny Objects, 2-Hop & FTS5 (`src/graph.mjs`):** `putChunkedPack` (`<= 90`-param `IN` dedupe across both `blobs` and `blob_manifests`, auto-promote `> 4 MiB` blobs, pre-validation rollback safety, bounded `db.batch()` waves); `queryTwoHop` (`?node=<id>&hops=2`, strict `number()` `before` validation, safe-int cursor, self-loop & same-edge cycle guards, global `maxQueries = 32` D1 statement budget per invocation returning explicit `resumeCursor` `${e1.seq}:${e2Before}` or `${lastE1.seq}:1` when exhausted); `searchGraph` (materialized `WITH fts_hits AS MATERIALIZED (SELECT oid, bm25(objects_fts) AS rank ...)` CTE before `GROUP BY oid` + room filter before `LIMIT` + strict regex `parseSearchCursor` `(rank, seq)` pagination; `catch` narrowed strictly to missing-FTS5 errors; dup-free `NOT EXISTS` `LIKE` room pagination). Note: `objects_fts` triggers currently insert up to 3 rows per text+blob+preview post (deduplicated at query time by `GROUP BY oid`).
- **`GRAPH_HISTORY` & `GRAPH_SHARDS` (`src/graph.mjs`):** `archived_windows` fallback in `checkMirror`; eager `rooms` + strict `shardId` (non-empty string, no duplicate/`__proto__`/`constructor`/`prototype`/`id`-binding collisions) validation in `parseShardConfig`; `resolveGraphShard` (room overrides + FNV-1a + `active|frozen|sealed` + `expectedEpoch` fencing) & `federatedFeed` (single-shard room fast path; `<= 4` concurrent scatter-gather + k-way merge with null-prototype `watermarks` + `Object.hasOwn`, strict `decodeShardCursor` requiring exact `{"v","dir","watermarks"}` top-level keys, preserved initial `after`/`before` bounds on page 2+; full `#27716` `ownTarget()` support). `GRAPH_SHARDS` `POST` validates `content-type: application/json`, `content-length <= 900000`, and `?room=` vs `body.room` before buffering; sharded `?q=`/`?node=` run strict param validation + cross-shard dedup as single-page scatter-gather (`next: null`).
- **Private Saves `> 32 MiB`, `206 Range` & Tombstone Compaction (`src/save-objects.mjs`):** `save_chunks`, `save_parts`, `save_uploads`, `save_retired_chunks`, `save_heads_gc`; strict integer `content-length` regex; `upload_init|part|commit|abort|status` up to `maxChunkedObject = 2 GiB`, `maxChunkedTotal = 5 GiB` (`maxObject = 32 MiB` / `maxTotal = 512 MiB` preserved for legacy single-POST writes; `upload_part` pre-inserts `save_retired_chunks` lease before `bucket.put()` and re-checks live `save_uploads` inside `transactionSync`; `upload_commit` asserts `up.base === c.base` and retires the session atomically — `up.hash` is explicitly client-declared metadata for multi-part saves while per-chunk SHA-256 is verified on every `upload_part` and `read()`); `Range`/strict quoted `If-Range`/`c.range`/`offset`+`length` `206`/`416` (`length === 0 -> 416`); refcount/retired-safe `compactTombstones` honoring `MIN_REPLAY_GRACE_MS` (5 min) and `DEFAULT_TOMBSTONE_GRACE_MS` (7 d).

---

## 4. Executed Test Results (`7ef0c1a9` merge + Iteration 3 Fixes)

Host: Node `v22.23.5`, `Intel(R) Xeon(R) CPU @ 2.30GHz`, 4 vCPU, 15 GiB RAM, shared overlay `/`.

| Command (Cwd: `pkgs/id-explorer` unless noted) | Result | Notes |
|---|---|---|
| `npm --prefix pkgs/id-explorer test` (repo root) | **801/805 pass, 0 fail, 4 pre-existing skips** (`119,995.72 ms`) | Full suite incl. `graph-pbt-mbt` (`13/13`), `graph-scale-miniflare` (`3/3`, live `workerd` D1/R2), `graph-search` (`2/2`, live `workerd` FTS5 + LIKE mock fallback), `activity`, `public-graph`, `save-objects`, `feed-index`, `actor-window`, and all sibling packages incl. newly merged `origin/main` `7ef0c1a9` tests; 4 skipped tests are pre-existing optional staged-Wasm tests. |
| `node --test test/graph-pbt-mbt.test.mjs` | **13/13 pass, 0 fail** (`17,242.44 ms`) | Adds `M2c Iteration 3 regressions` (`claim_id` migration, async D1 `GRAPH_INIT_PENDING_CAP_RACE` 40×init=32 & 5×1.5 GiB=2, strict `upload=init`/`part` CL + forged length check, `GRAPH_PART_ROLLBACK_CLOBBER`, `SAME_HASH_RETRY_DELETE`, `DANGLING_PREV`, `GRAPH_GC_PART_TOCTOU_DELETE` grace + `delHook` fence + delete-error reset, `queryTwoHop` `10 × 1,020` `<= 32` stmts/page + `before: "0"` `400`, `parseShardConfig`/`decodeShardCursor`/`parseSearchCursor` hygiene) and kills all 8 previously surviving Wave-2 real-guard mutants (`N02`, `N09`, `N13`, `N15`, `N18b`, `M6c`, `M17`, `M18`) plus 3 Wave-3 guard mutants (`W3_INIT_CAP_TOCTOU`, `W3_TWOHOP_BUDGET`, `W3_GC_DELETE_FENCE`) — `11/11` KILLED in isolated `/tmp` sandbox. |
| `node test/measure-feeds.mjs --bogus-flag` / `node test/graph-scale-bench.mjs --bogus-flag` | **exit `2` on both** | Strict `#3352` CLI usage error exit code `2` before any SQLite or temp-dir I/O (verified in Iteration 2; CLI scripts untouched in Iteration 3). |
| `python3 -I scripts/research_workflow.py check --repo-root .` | **exit `0`, `"ok": true`** | Verified after final doc edit. |

---

## 5. Verbatim Benchmark Outputs (Executed vs Projected)

### 5.1 `test/measure-feeds.mjs` (`100k` & `1M`, baseline & mixed — Executed)
- `node test/measure-feeds.mjs --rows 100000 --shard-size 25000`:
  ```json
  {"rows":100000,"shards":4,"shard_size":25000,"mixed":false,"peak_file_bytes":3923968,"bytes_per_row":156.96,"elapsed_s":0.738,"max_rss_kib":41828,"local_compute_us":{"p50":29.529,"p95":505.359,"p99":5978.208},"method":"warm SQLite prepare + page incl. lookahead, one sample per shard (excludes WAN RTT & R2)","fixture":"sequential files, compact synthetic IDs, sparse previews, no payloads","timing":{"recent-before":{"p50_ms":0.3,"p95_ms":0.5862,"p99_ms":0.5862},"recent-after":{"p50_ms":0.3292,"p95_ms":0.6957,"p99_ms":0.6957},"forum-before":{"p50_ms":0.3752,"p95_ms":0.546,"p99_ms":0.546},"forum-after":{"p50_ms":0.3333,"p95_ms":13.5649,"p99_ms":13.5649},"mine-before":{"p50_ms":0.2396,"p95_ms":0.6431,"p99_ms":0.6431},"mine-after":{"p50_ms":0.2462,"p95_ms":0.4552,"p99_ms":0.4552},"target-before":{"p50_ms":0.3325,"p95_ms":0.567,"p99_ms":0.567},"target-after":{"p50_ms":0.276,"p95_ms":1.2347,"p99_ms":1.2347}}}
  ```
- `node test/measure-feeds.mjs --rows 100000 --shard-size 25000 --mixed`:
  ```json
  {"rows":100000,"shards":4,"shard_size":25000,"mixed":true,"peak_file_bytes":7266304,"bytes_per_row":290.65,"elapsed_s":1.27,"max_rss_kib":44864,"local_compute_us":{"p50":26.689,"p95":384.532,"p99":2681.087},"method":"warm SQLite prepare + page incl. lookahead, one sample per shard (excludes WAN RTT & R2)","fixture":"sequential files, compact IDs, objects+events+post_context+hubs+dup_hashes","timing":{"recent-before":{"p50_ms":0.3007,"p95_ms":0.6204,"p99_ms":0.6204},"recent-after":{"p50_ms":0.2796,"p95_ms":0.3939,"p99_ms":0.3939},"forum-before":{"p50_ms":0.2551,"p95_ms":3.1679,"p99_ms":3.1679},"forum-after":{"p50_ms":0.3056,"p95_ms":11.2668,"p99_ms":11.2668},"mine-before":{"p50_ms":0.2354,"p95_ms":0.2935,"p99_ms":0.2935},"mine-after":{"p50_ms":0.2319,"p95_ms":0.3134,"p99_ms":0.3134},"target-before":{"p50_ms":0.2648,"p95_ms":0.6025,"p99_ms":0.6025},"target-after":{"p50_ms":0.2291,"p95_ms":0.2538,"p99_ms":0.2538}}}
  ```
- `node test/measure-feeds.mjs --rows 1000000 --shard-size 1000000`:
  ```json
  {"rows":1000000,"shards":1,"shard_size":1000000,"mixed":false,"peak_file_bytes":151797760,"bytes_per_row":151.8,"elapsed_s":15.464,"max_rss_kib":244152,"local_compute_us":{"p50":244.264,"p95":5740.703,"p99":5740.703},"method":"warm SQLite prepare + page incl. lookahead, one sample per shard (excludes WAN RTT & R2)","fixture":"sequential files, compact synthetic IDs, sparse previews, no payloads","timing":{"recent-before":{"p50_ms":1.0958,"p95_ms":1.0958,"p99_ms":1.0958},"recent-after":{"p50_ms":0.7731,"p95_ms":0.7731,"p99_ms":0.7731},"forum-before":{"p50_ms":0.8604,"p95_ms":0.8604,"p99_ms":0.8604},"forum-after":{"p50_ms":0.9022,"p95_ms":0.9022,"p99_ms":0.9022},"mine-before":{"p50_ms":13.1882,"p95_ms":13.1882,"p99_ms":13.1882},"mine-after":{"p50_ms":0.3416,"p95_ms":0.3416,"p99_ms":0.3416},"target-before":{"p50_ms":0.3229,"p95_ms":0.3229,"p99_ms":0.3229},"target-after":{"p50_ms":0.5066,"p95_ms":0.5066,"p99_ms":0.5066}}}
  ```
- `node test/measure-feeds.mjs --rows 1000000 --shard-size 1000000 --mixed`:
  ```json
  {"rows":1000000,"shards":1,"shard_size":1000000,"mixed":true,"peak_file_bytes":287817728,"bytes_per_row":287.82,"elapsed_s":21.345,"max_rss_kib":369604,"local_compute_us":{"p50":121.665,"p95":456.792,"p99":456.792},"method":"warm SQLite prepare + page incl. lookahead, one sample per shard (excludes WAN RTT & R2)","fixture":"sequential files, compact IDs, objects+events+post_context+hubs+dup_hashes","timing":{"recent-before":{"p50_ms":0.4413,"p95_ms":0.4413,"p99_ms":0.4413},"recent-after":{"p50_ms":0.359,"p95_ms":0.359,"p99_ms":0.359},"forum-before":{"p50_ms":0.3964,"p95_ms":0.3964,"p99_ms":0.3964},"forum-after":{"p50_ms":0.2975,"p95_ms":0.2975,"p99_ms":0.2975},"mine-before":{"p50_ms":4.9759,"p95_ms":4.9759,"p99_ms":4.9759},"mine-after":{"p50_ms":0.3495,"p95_ms":0.3495,"p99_ms":0.3495},"target-before":{"p50_ms":0.3465,"p95_ms":0.3465,"p99_ms":0.3465},"target-after":{"p50_ms":0.3532,"p95_ms":0.3532,"p99_ms":0.3532}}}
  ```

### 5.2 `test/graph-scale-bench.mjs` (`1M full-FTS5`, `1M compact`, `10M compact`, `tinyBatchScaling`, `65,536` churn, `1,056 MiB` streaming — Executed)

1. **`--tiers 1000000 --samples 100 --skip-sharded-100m --skip-tiny --skip-media --skip-churn` (Iteration 2 uncontended re-measurement with real FTS5 verified via non-`like:` cursor assertion):**
   - `1,050,000` object rows (`full-fts5`): `1,802,137,600 B` (`1.678 GiB`, `1,716.3 B/row`), `loadMs: 9533.4`, `indexMs: 20154.9`, `totalBuildMs: 29688.4`, `35,367 rows/s`, `maxRssKiB: 315172`.
   - `local_compute_us`: `{ p50: 11.332, p95: 54.182, p99: 169.273 }`.
   - `feeds_ms`: `recent { p50: 0.3677, p95: 0.8744, p99: 1.8385 }`, `forum { p50: 0.3549, p95: 0.7687, p99: 1.8755 }`, `mine { p50: 0.5437, p95: 1.0609, p99: 1.9912 }`, `target { p50: 0.41, p95: 0.9698, p99: 1.557 }`.
   - `hub_1hop_ms`: `{ p50: 0.1881, p95: 0.4019, p99: 0.6788 }`; `hub_2hop_ms`: `{ p50: 2.158, p95: 4.7382, p99: 6.0937 }`.
   - **`fts5_room_search_ms` (REAL FTS5, non-`like:` cursor verified):** **`{ p50: 1020.3797, p95: 1878.6221, p99: 1883.2057 }`** (`>= 100 ms`, `#27755` — note earlier `1,447.36 / 2,179.39 / 10,846.17 ms` run had hit pre-M2c `min(bm25(objects_fts))` `SQLITE_ERROR` and silently fallen back to `LIKE`); `like_fallback_ms` (dup-free `NOT EXISTS` room index): `{ p50: 0.5094, p95: 0.998, p99: 0.998 }`.
   - *(From Iteration 1 `--tiers 1000000 --samples 200 --skip-media --skip-sharded-100m`, unaffected subsystems:)* `tinyBatchScaling` (`putChunkedPack`): `250 -> 73.65 ms (3394 objs/s, 1 batch, 212 unique)`, `1000 -> 213.65 ms (4680 objs/s, 2 batches, 850 unique)`, `10000 -> 5311.73 ms (1883 objs/s, 17 batches, 8500 unique)` (`>= 100 ms`, `#27913`); `saveObjectsChurn65536`: `tombstonesSeeded: 65536`, `seedMs: 1305.8`, `compactMs: 25649.7` (`>= 100 ms`, `#27758`), `reclaimedNames: 65536`, `postCompactNames: 0`, `postCompactBytes: 0`, `postCompactChunkedBytes: 0`.
2. **`--tiers 1000000 --compact-all --samples 100 --skip-sharded-100m --skip-tiny --skip-media --skip-churn`:**
   - `1,050,000` object rows (`compact-s3.2`): `178,298,880 B` (`0.166 GiB`, `169.8 B/row`), `loadMs: 12389.2`, `indexMs: 14330.5`, `totalBuildMs: 26719.7`, `39,297 rows/s`, `maxRssKiB: 222156`.
   - `local_compute_us`: `{ p50: 12.453, p95: 82.203, p99: 6003.393 }`.
   - `feeds_ms`: `recent { p50: 0.3306, p95: 19.0652, p99: 24.4514 }`, `forum { p50: 0.3286, p95: 8.5685, p99: 13.038 }`, `mine { p50: 0.1488, p95: 4.4953, p99: 10.5814 }`, `target { p50: 0.6095, p95: 11.5733, p99: 25.1904 }`; `hub_1hop_ms`: `{ p50: 0.0498, p95: 0.1436, p99: 4.6612 }`.
3. **`--tiers 10000000 --compact-all --samples 100 --skip-sharded-100m --skip-tiny --skip-media --skip-churn`:**
   - `10,050,000` object rows (`compact-s3.2`): `1,777,512,448 B` (`1.655 GiB`, `176.9 B/row`, `exceedsCloudflareD1Cap10GB: false`), `loadMs: 100178.5`, `indexMs: 83612.4`, `totalBuildMs: 183790.9`, **`54,682 rows/s`**, `maxRssKiB: 306772`.
   - `local_compute_us`: `{ p50: 25.185, p95: 77.608, p99: 209.716 }`.
   - `feeds_ms`: `recent { p50: 6.0538, p95: 9.2061, p99: 11.4329 }`, `forum { p50: 1.1664, p95: 4.4431, p99: 6.0099 }`, `mine { p50: 0.1302, p95: 0.2395, p99: 4.2332 }`, `target { p50: 2.8852, p95: 6.9799, p99: 9.4082 }`; `hub_1hop_ms`: `{ p50: 0.2069, p95: 1.1646, p99: 2.4884 }`.
4. **`--skip-tiers --skip-sharded-100m --skip-tiny --skip-churn --large-mib 1056`** (`1,107,296,256 B` = `1.031 GiB`; throughput divides by `1024 * 1024`, accurately labeled **`MiB/s`** in Iteration 2 `writeMiBps`/`readMiBps`):
   - `graph.mjs` BLAKE3 (`256 KiB` × `4,224` chunks, `merkle: true`): `writeMs: 174469.1` (**`6.05 MiB/s`**), `readMs: 144457` (**`7.31 MiB/s`**), `range40B_ms { p50: 50.3798, p95: 64.7975, p99: 64.7975 }`, `range64KiB_ms { p50: 51.007, p95: 57.6447, p99: 57.6447 }`, `r2Ops { putOps: 4225, getOps: 4286, bytesWritten: 1108221568, bytesRead: 1123549184, uniqueObjects: 4225 }`, `rssBeforeKiB: 36220`, `rssAfterWriteKiB: 144148`, `rssPeakKiB: 148040`, **`rssDeltaMiB: 109.2`** (`< 128 MiB` delta; total process peak `191,116 KiB` including `save-objects` `4 MiB` buffer).
   - **Independent `O(1)` JS heap verification (`aud_1` & `chal_1`):** Scaling `putLargeGraphBlob` across `16 MiB -> 64 MiB -> 128 MiB` (`256 KiB` chunks, `merkle: true`, `null-r2` with `--expose-gc`) held `heapUsedMiB` at `6.89 -> 5.79 -> 8.08 MiB`, post-GC `arrayBufMiB = 0.02 MiB`, `externalMiB = 2.86–2.92 MiB` (`64+ MiB`), and plateaued `maxRssMiB` at `72.37 -> 117.18 -> 118.13 MiB` (`disk-r2`: `77.16 -> 118.82 -> 120.30 MiB`), proving payload chunk buffering is genuinely `O(1)` bounded RAM and the `109.2 MiB` RSS delta reflects V8/malloc backing-store high-water retention (with only `O(N / chunkBytes)` metadata in `chunksMeta`/`seenHashes`).
   - `save-objects.mjs` WebCrypto SHA-256 (`4 MiB` × `264` parts): `writeMs: 16357.7` (**`64.56 MiB/s`**), `range40B_ms { p50: 81.8119, p95: 147.219, p99: 147.219 }` (`>= 100 ms` at `p95`, `#27756`).

### 5.3 Honest Projections (NOT Executed on This Shared Devbox)
- **`100M` single-shard compact-s3.2 (`--tiers 100000000`):** NOT executed (shared overlay `/` had only `16–22 GiB` free during concurrent worktree activity). Extrapolating linearly from measured `10M compact-s3.2` (`176.9 B/row`, `54,682 rows/s`): **`~17.7 GB` (`~16.5 GiB`)**, which **exceeds** Cloudflare D1's `10 GB` single-DB cap (`C15`) and would take `~30 min` to populate on 4 vCPU.
- **`10 x 10M` `GRAPH_SHARDS` (`100M` total):** Attempted accidentally when `--skip-tiers` omitted `--skip-sharded-100m`, aborted at shard 3 (`6.2G` written, `/` dropped to `16G` free) and cleaned up. Measured per-shard size is `1.655 GiB` (`< 10 GB` D1 cap with `6×` headroom); projected 10-shard total is `~16.55 GiB` across 10 independent D1 bindings (`<= 4` concurrent scatter-gather reads).

---

## 6. Single-Shard `100M+` vs `10×` Horizontal Sharding & `<10 ms` / `<1 ms` Latency Roadmap

### 6.1 Dual-Perspective Capacity Scaling (`10M -> 100M -> 1B+`)
- **Single-shard cap to `100M+`:** At measured `176.9 B/row` (`compact-s3.2`), one `10 GB` D1 DB fits `~56.5M` rows (`~10 GB / 176.9 B`). To reach `100M+` in a single `10 GB` file (`<= 95 B/row`), intern `actor`/`room` strings into integer dictionary tables, drop redundant JSON syntax from `objects.body` (compact binary/columnar columns or CBOR), keep `<= 4` covering indexes, and move full-text/body blobs to R2 (`id.blob/v1`) or sealed `GRAPH_LOG_*` mirrors (`#27746`, `#27791`, `#27811`).
- **Horizontal `10×` sharding (`GRAPH_SHARDS`):** At `1.655 GiB` per `10M` shard, `10 × 10M` (`100M` total) keeps every D1 shard at `16.6%` of the `10 GB` cap (`C15`), and `100` shards (`GRAPH_SHARD_0..99`, within the `128`-shard limit in `parseShardConfig`) reach `1B` rows (`~166 GiB` aggregate) with `O(1)` single-shard room reads and `<= 4`-way bounded scatter-gather for global feeds (`#27807` covers eliminating global write freezes during migration).

### 6.2 `<10 ms` / `<1 ms` Latency Roadmap (Separating Local Compute vs WAN RTT)
| Layer / Path | Measured Local | Modeled Metro/WAN RTT (`C26`) | Path to `<10 ms` / `<1 ms` |
|---|---|---|---|
| Query build (`feedQuery`) | `12–26 µs p50` | `0 ms` (in-Worker) | Already `< 1 ms`. |
| `10M` compact feed reads (`recent`/`forum`/`mine`/`target`) | `0.13–6.05 ms p50`, `0.24–9.21 ms p95` | `+5–20 ms` same-metro, `+50–150 ms` cross-continent | Covering index `events(seq, room, id, actor, created)` + hot-page ring buffer in Worker/CDN isolate (`< 1 ms` warm edge cache; `< 10 ms` same-metro D1 read replica). |
| `1M` dense-term FTS5 room search (`#27755`) | **`1,020 ms p50 / 1,879 ms p95`** (real FTS5, non-`like:`) | `+5–150 ms` | Store `room`/`seq UNINDEXED` in `objects_fts`, coalesce 3× insert triggers, avoid `GROUP BY` temp B-trees, add `sort=recent` (dup-free `LIKE` room-index fallback already measures `0.51 ms p50 / 1.00 ms p95`). |
| `putChunkedPack` `10k` tiny objects (`#27913`) | **`5,311.73 ms`** (`1,883 objs/s`) | **`+1–3 s`** (`95` serial `IN` queries!) | Pipeline `IN` dedupe queries inside `db.batch()` (`95 -> 2` RTTs), batch FTS5 writes, WASM-SIMD BLAKE3 (`#27756`), chunked `?pack=init|part|commit`. |
| `1,056 MiB` BLAKE3 stream / `206 Range` (`#27756`) | `6.05 MiB/s` write, `7.31 MiB/s` read; `40B` `p95=64.8 ms` (`graph`), **`147.2 ms` (`save-objects`)** | `+10–100 ms` R2 hop | WASM-SIMD BLAKE3 or BoringSSL `checksums.sha256` on Worker hot path; `8–64 KiB` sub-chunk leaf hashes; direct-to-R2 presigned multipart (`C10`); immutable CDN edge `rangeCache` (`< 1 ms` warm). |
| `65,536` save tombstone sweep (`#27758`) | **`25,649.7 ms`** | DO-local SQLite | Cap `maxCompact <= 4,096`/alarm tick (`~1.6 s`), re-arm `60 s` alarm; shard DOs `10×` by `kind:prefix`. |

---

## 7. Checked & Filed GitHub Issues (Epic `#27657` / `#27667`)

- **Previously open & verified (no duplicates filed):**
  - `#27745` — Forward `Range`/`If-Range`/`x-graph-epoch` in `src/public.ts` & decouple `admitGraph` `30/min` cap.
  - `#27746` — Raise native graph trial beyond 4M descriptors & reduce bytes/object.
  - `#27747` — Raise `graph/pack.mjs` `1 GiB` descriptor cap & wire `archived_windows` pruning in `history-snapshot.mjs`.
  - `#27755` — Reduce `1M` dense-term FTS5 room search `p95` (`1,951 ms` baseline) to `<10 ms` / `<1 ms` local *(updated with Iteration 2 correction & real FTS5 `1,020.38 ms p50 / 1,878.62 ms p95 / 1,883.21 ms p99` in [`#27755#issuecomment-7857178362`](https://github.com/developing-today/code/issues/27755#issuecomment-7857178362))*.
  - `#27756` — Replace pure-JS BLAKE3 hot-path & `4 MiB` verified chunk reads (`>100 ms`) to fit Worker `30 s` `C2` *(updated with `2026-12-18` `6.05 MiB/s` write, `7.31 MiB/s` read, `rssDelta = 109.2 MiB`, `save-objects 64.56 MiB/s` / `p95 = 147.2 ms`)*.
  - `#27758` — Document & `10×`-shard Private Saves limits (`65,536` keys, `512 MiB` inline, `5 GiB` R2, `10 GB` DO `C8`) *(updated with `25,649.7 ms` sweep measurement)*.
  - `#27791` — `10M` native object trial `15.52 GB` / `5.65 ms p95` author pages.
  - `#27807` — Avoid global write freezes during graph partition migration.
  - `#27811` — Take `100M` single-file ID property test to `1B` and control index overhead.
  - `#27817` — Partition `8.46 GB` ID directory and bound global ranking reads at `1B` properties.
- **Newly filed this round:**
  - **`#27913`** (`https://github.com/developing-today/code/issues/27913`) — `[ID Super] Batch putChunkedPack blob dedupe IN-queries and reduce 10k tiny-object ingest latency (5.31 s -> <100 ms/batch)`.

---

## 8. Acceptance Criteria (**Verified when:**)

**Verified when:**
1. Full `npm --prefix pkgs/id-explorer test` passes (`801/805` pass, `0` fail, `4` pre-existing optional staged-Wasm skips) on merged `origin/main` `7ef0c1a9` + Iteration 3 fixes, including real FTS5 non-`like:` execution in `node:sqlite 3.54.1` and live Miniflare `workerd` D1, atomic conditional `upload=init` pending-cap insert (`32` / `4 GiB`), `claim_id` migration + `graph_chunk_leases` + two-phase `graph_retired_chunks` GC fencing, strict `upload=init`/`part` `content-length`, `queryTwoHop` `<= 32` D1 statements/invocation with explicit `resumeCursor` and `before: "0" -> 400`, `parseShardConfig`/`decodeShardCursor`/`parseSearchCursor` hygiene, all 8 Wave-2 surviving real-guard mutants (`N02`, `N09`, `N13`, `N15`, `N18b`, `M6c`, `M17`, `M18`) plus 3 Wave-3 guard mutants killed (`11/11`), VETO-2 fail-closed `>64`-part upload verification & R2 `head()`, `GRAPH_COMPLETE_NONATOMIC`, `putPool` rejection tracking, `federatedFeed` page-2 bound preservation, `putChunkedPack` `>4 MiB` `200`/`206`/dedupe, `GRAPH_SHARDS` `POST` OOM/room-mismatch guards, `save-objects.mjs` pre-leased `upload_part` & `up.base`, and RFC 9110 `length=0 -> 416` & strict `If-Range`.
2. `test/measure-feeds.mjs` (`100k` & `1M` baseline/mixed) and `test/graph-scale-bench.mjs` (`1M full-FTS5` re-measured with real non-`like:` FTS5 execution, `1M compact-s3.2`, `10M compact-s3.2`, `tinyBatchScaling` `250/1k/10k`, `65,536` tombstone churn, and `1,056 MiB` `>= 1 GiB` streaming + `206 Range` in both `graph.mjs` & `save-objects.mjs`) execute with verbatim results recorded above; `100M` single-shard and `10 x 10M` sharded runs are explicitly marked **projected (not executed)**; `O(1)` JS heap behavior and `rssDeltaMiB = 109.2 MiB` / `MiB/s` labels are honestly recorded.
3. GitHub sub-issues under `#27657` / `#27667` cover every measured ceiling / `>= 100 ms` path (`#27745`–`#27747`, `#27755`, `#27756`, `#27758`, `#27913`), `doc/README.md` indexes this record, zero forbidden paths are touched, `#3352` CLI usage errors exit `2`, and `python3 -I scripts/research_workflow.py check --repo-root .` exits `0` (`"ok": true`).

---

## Change log

- `2026-12-18T12:50:00Z` — Initial design record created prior to implementation (`m2c_worker_impl`, baseline `origin/main` `5ae1f160`).
- `2026-12-18T23:47:00Z` — Checkpointed WIP (`0ed127fd`), merged `origin/main` `a69ee4ca` (`894e27f3`), reconciled `#27716` `ownTarget()` / `feed=mine&target` (fixed 3 bugs in `federatedFeed()` + `after=<N>` overwrite + added `Regression #27716`), stabilized `graph-scale-miniflare.test.mjs` `32 MiB+1` early-413 check per `2b746e35`, fixed `--skip-media` churn tenant marker in `graph-scale-bench.mjs`, recorded verbatim executed test/benchmark results (`100k`/`1M` `measure-feeds.mjs`, `1M` full-FTS5, `1M` & `10M` compact-s3.2, `10k` tiny batch, `65,536` churn, `1,056 MiB` streaming), added `doc/super/bench/` non-duplication note, filed `#27913`, and updated `#27756`/`#27758` measurements (`m2c_r2_worker_1`).
- `2026-12-19T00:20:00Z` — Merged `origin/main` `2a9740cb` (`3ef8e17b`, resolving `doc/README.md` conflict keeping both M2c and M2d entries); remediated ALL Wave-1 forensic/review/challenge findings (`VETO-1`: materialized `bm25(objects_fts)` CTE + narrowed `catch` + dup-free `LIKE` pagination; `VETO-2`: reject `expectedHash` for `>64` parts at init/complete + pooled R2 `head()` check; `GRAPH_COMPLETE_NONATOMIC`, `GRAPH_GC_PART_RACE`, `putLargeGraphBlob` chunk-first insert, `putPool`/`putLargeGraphBlob` microtask rejection-drop bug; `federatedFeed` initial `after`/`before` preservation + strict `decodeShardCursor` + eager `rooms` validation + sharded `?q=`/`?node=`; `putChunkedPack` `>4 MiB` `root_hash` lookup/dedupe; `GRAPH_SHARDS` `POST` OOM/room-mismatch guards; `save-objects.mjs` pre-leased `upload_part` + `up.base` check + strict integer `content-length` + client-declared `up.hash` documentation; RFC 9110 `length=0 -> 416`, strict quoted `If-Range` on `offset`/`length`, contiguous chunk checks; `queryTwoHop` safe-int cursor/self-loop/continuation; `#3352` exit code `2` & `--skip-tiers` coupling & `MiB/s` relabeling); killed surviving mutants `M09`/`M10`/`M17`/`M18`/`M20`–`M23`/`M6a`/`M6c`/`M6d`/`M6e`/`M6h`; re-measured real uncontended `1M` FTS5 (`1,020.38 ms p50 / 1,878.62 ms p95 / 1,883.21 ms p99`), posted correction to `#27755`, added `aud_1`/`chal_1` `O(1)` JS heap verification, and passed full `npm --prefix pkgs/id-explorer test` (`765/769` pass, `0` fail, `4` pre-existing skips) (`m2c_r2_worker_2`).
- `2026-12-19T00:46:00Z` — Merged `origin/main` `7ef0c1a9`; remediated ALL Wave-2 challenge defects (`GRAPH_INIT_PENDING_CAP_RACE` folded into single atomic conditional `INSERT ... SELECT ... WHERE`; `GRAPH_PART_ROLLBACK_CLOBBER`, `GRAPH_PART_SAME_HASH_RETRY_DELETE`, and `GRAPH_PART_ROLLBACK_DANGLING_PREV` eliminated via pre-put `graph_chunk_leases` leaving `graph_upload_parts` untouched until `claim_id`-tagged post-put upsert + safe `PRAGMA table_info` `ALTER TABLE` migration; `GRAPH_GC_PART_TOCTOU_DELETE` closed via two-phase `graph_retired_chunks` with `DEFAULT_GRAPH_GC_GRACE_MS = 5 min`, atomic `'deleting'` token fence, and failed-delete `'pending'` reset; strict integer `content-length` + `rawBytes.byteLength === len` on `upload=init`/`part`; `queryTwoHop` capped at `maxQueries = 32` D1 statements/invocation with explicit `resumeCursor` and `number()` `before` validation; `parseShardConfig` duplicate/reserved/collision `503` checks + null-prototype `federatedFeed` `watermarks` + `decodeShardCursor` exact 3-key check + strict `parseSearchCursor` regex); fixed vacuous `GRAPH_GC_PART_RACE` test (`makeR2Mock` realistic `onlyIf` + `initExp` expiry ordering + `setDelHook`), fixed stale hardcoded `"content-length"` values caught by the new `init` check, killed `11/11` mutants (`N02`, `N09`, `N13`, `N15`, `N18b`, `M6c`, `M17`, `M18`, `W3_INIT_CAP_TOCTOU`, `W3_TWOHOP_BUDGET`, `W3_GC_DELETE_FENCE`), used `.bind().all()` on `init()` `PRAGMA` check for mock compatibility, and passed full `npm --prefix pkgs/id-explorer test` (`801/805` pass, `0` fail, `4` pre-existing skips) (`m2c_r2_worker_3`).
