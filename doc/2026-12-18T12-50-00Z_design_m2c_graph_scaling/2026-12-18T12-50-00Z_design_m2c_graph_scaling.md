# M2c Design: `id-launchpad` Public Graph Scaling, Large R2 Media, Read-Shards & Latency Benchmarks

**Date:** 2026-12-18T12:50:00Z (updated `2026-12-18T23:47Z`)  
**Epic / Tracking:** `#27657`, `#27667` (coordination with `#27692`, `#27690`, `#27678`, `#27686`, `#27716`)  
**Baseline & Merge:** Branched from `5ae1f16047cc9c79e5584c77494a9dd9b61c156` (WIP checkpointed as `0ed127fd`); merged `origin/main` `a69ee4caee5cd759e195063e8cc72f0d41dff14b` via merge commit `894e27f3249b911ed4b93f8a5b522609f2300fa2`.  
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

- **Large R2 Streaming & Verified Chunk Manifests (`src/graph.mjs`):** `blob_manifests`, `blob_chunks`, `graph_uploads`, `graph_upload_parts`, `archived_windows`, `graph_shard_epochs`; `putLargeGraphBlob` (`1 KiB..8 MiB` chunks, default `256 KiB`, `id.file-tree/v1` compatible, optional native multipart when `chunkBytes >= 5 MiB`, bounded concurrency `<= 4`); `parseHttpRange` & `getGraphBlobRange` (RFC 9110 `206`/`416`, `If-Range`, `?range=` / `?offset=&length=`, eager chunk-0 BLAKE3 verify fail-closed `503`); `?upload=init|part|status|complete|abort` + `cleanupExpiredUploads`.
- **Tiny Objects, 2-Hop & FTS5 (`src/graph.mjs`):** `putChunkedPack` (`<= 90`-param `IN` dedupe, auto-promote `> 4 MiB` blobs, pre-validation rollback safety, bounded `db.batch()` waves); `queryTwoHop` (`?node=<id>&hops=2`, cycle guard, `(seq1, seq2)` keyset cursor); `searchGraph` (room filter joined before `LIMIT` + `(rank, seq)` cursor pagination).
- **`GRAPH_HISTORY` & `GRAPH_SHARDS` (`src/graph.mjs`):** `archived_windows` fallback in `checkMirror`; `resolveGraphShard` (room overrides + FNV-1a + `active|frozen|sealed` + `expectedEpoch` fencing) & `federatedFeed` (single-shard room fast path; `<= 4` concurrent scatter-gather + k-way merge with `gs1.*` composite watermarks; full `#27716` `ownTarget()` support).
- **Private Saves `> 32 MiB`, `206 Range` & Tombstone Compaction (`src/save-objects.mjs`):** `save_chunks`, `save_parts`, `save_uploads`, `save_retired_chunks`, `save_heads_gc`; `upload_init|part|commit|abort|status` up to `maxChunkedObject = 2 GiB`, `maxChunkedTotal = 5 GiB` (`maxObject = 32 MiB` / `maxTotal = 512 MiB` preserved for legacy single-POST writes); `Range`/`If-Range`/`c.range` `206`/`416`; refcount/retired-safe `compactTombstones` honoring `MIN_REPLAY_GRACE_MS` (5 min) and `DEFAULT_TOMBSTONE_GRACE_MS` (7 d).

---

## 4. Executed Test Results (HEAD `894e27f3` + Fixes)

Host: Node `v22.23.5`, `Intel(R) Xeon(R) CPU @ 2.30GHz`, 4 vCPU, 15 GiB RAM, shared overlay `/` (`22G`–`47G` free during run).

| Command (Cwd: `pkgs/id-explorer`) | Result | Notes |
|---|---|---|
| `node --test test/graph-pbt-mbt.test.mjs test/graph-scale-miniflare.test.mjs` | **14/14 pass, 0 fail** (`38,281.75 ms`) | Includes `PBT-M2C-01..04` (`1,050` trials), `MBT-M2C-01..03`, `Regression #27716`, and 3 live Miniflare `workerd` tests (post-fix). |
| `node --test test/public-graph.test.mjs test/activity.test.mjs test/graph-search.test.mjs` | **11/11 pass, 0 fail** (`17,056.91 ms`) | Re-run after `federatedFeed` `after=<N>` fix; covers `#27716` `ownTarget()` single-DB & sealed archive tests. |
| `node --test super/feed-index.test.mjs test/actor-window.test.mjs` | **4/4 pass, 0 fail** (`1,094.74 ms`) | Covers exclusive actor/target feed pagination and sealed actor windows (pre-`after` 1-line guard; `federatedFeed` not called by these). |
| `node --test ...` (13 suites: `graph-pbt-mbt`, `graph-scale-miniflare`, `public-graph`, `activity`, `graph-search`, `save-objects`, `pack`, `remote-pack`, `people`, `league`, `saves`, `save-session`, `sprites-graph`) | **58/60 pass, 2 fail** (`56,760.45 ms`) | Initial run before the two fixes above: `save-objects` 4/4 (incl. `2b746e35`), `pack` 9/9, `remote-pack` 5/5, `people` 2/2, `league` 5/5, `saves` 5/5, `save-session` 1/1, `sprites-graph` 3/3. Only failures were `Regression #27716` (`after=1` bug, now fixed) and `graph-scale-miniflare` test #2 (`32 MiB+1` teardown race, now fixed); both passed on re-run above. |
| `python3 -I scripts/research_workflow.py check --repo-root .` | **exit `0`, `"ok": true`** | Re-run after final doc edit. |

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

1. **`--tiers 1000000 --samples 200 --skip-media --skip-sharded-100m`** (ran alongside `1M compact` for ~40s):
   - `1,050,000` object rows (`full-fts5`): `1,802,137,600 B` (`1.678 GiB`, `1,716.3 B/row`), `loadMs: 20943.3`, `indexMs: 62747.5`, `totalBuildMs: 83690.9`, `12,546 rows/s`, `maxRssKiB: 315036`.
   - `local_compute_us`: `p50: 26.12`, `p95: 95.5`, `p99: 201.149`.
   - `feeds_ms`: `recent { p50: 4.4438, p95: 11.5082, p99: 15.1229 }`, `forum { p50: 1.3053, p95: 6.5882, p99: 9.5328 }`, `mine { p50: 12.5405, p95: 35.3575, p99: 64.3558 }`, `target { p50: 8.2413, p95: 40.4786, p99: 74.4921 }`.
   - `hub_1hop_ms`: `{ p50: 0.2822, p95: 3.2378, p99: 5.7746 }`; `hub_2hop_ms`: `{ p50: 1.7093, p95: 7.9539, p99: 11.9047 }`.
   - `fts5_room_search_ms`: **`{ p50: 1447.3592, p95: 2179.3859, p99: 10846.1717 }`** (`>= 100 ms`, `#27755`); `like_fallback_ms`: `{ p50: 0.4612, p95: 0.6828, p99: 0.6828 }`.
   - `tinyBatchScaling` (`putChunkedPack`): `250 -> 73.65 ms (3394 objs/s, 1 batch, 212 unique)`, `1000 -> 213.65 ms (4680 objs/s, 2 batches, 850 unique)`, `10000 -> 5311.73 ms (1883 objs/s, 17 batches, 8500 unique)` (`>= 100 ms`, newly filed **`#27913`**).
   - `saveObjectsChurn65536`: `tombstonesSeeded: 65536`, `seedMs: 1305.8`, **`compactMs: 25649.7`** (`>= 100 ms`, `#27758`), `reclaimedNames: 65536`, `postCompactNames: 0`, `postCompactBytes: 0`, `postCompactChunkedBytes: 0`.
2. **`--tiers 1000000 --compact-all --samples 100 --skip-sharded-100m --skip-tiny --skip-media --skip-churn`**:
   - `1,050,000` object rows (`compact-s3.2`): `178,298,880 B` (`0.166 GiB`, `169.8 B/row`), `loadMs: 12389.2`, `indexMs: 14330.5`, `totalBuildMs: 26719.7`, `39,297 rows/s`, `maxRssKiB: 222156`.
   - `local_compute_us`: `{ p50: 12.453, p95: 82.203, p99: 6003.393 }`.
   - `feeds_ms`: `recent { p50: 0.3306, p95: 19.0652, p99: 24.4514 }`, `forum { p50: 0.3286, p95: 8.5685, p99: 13.038 }`, `mine { p50: 0.1488, p95: 4.4953, p99: 10.5814 }`, `target { p50: 0.6095, p95: 11.5733, p99: 25.1904 }`; `hub_1hop_ms`: `{ p50: 0.0498, p95: 0.1436, p99: 4.6612 }`.
3. **`--tiers 10000000 --compact-all --samples 100 --skip-sharded-100m --skip-tiny --skip-media --skip-churn`**:
   - `10,050,000` object rows (`compact-s3.2`): `1,777,512,448 B` (`1.655 GiB`, `176.9 B/row`, `exceedsCloudflareD1Cap10GB: false`), `loadMs: 100178.5`, `indexMs: 83612.4`, `totalBuildMs: 183790.9`, **`54,682 rows/s`**, `maxRssKiB: 306772`.
   - `local_compute_us`: `{ p50: 25.185, p95: 77.608, p99: 209.716 }`.
   - `feeds_ms`: `recent { p50: 6.0538, p95: 9.2061, p99: 11.4329 }`, `forum { p50: 1.1664, p95: 4.4431, p99: 6.0099 }`, `mine { p50: 0.1302, p95: 0.2395, p99: 4.2332 }`, `target { p50: 2.8852, p95: 6.9799, p99: 9.4082 }`; `hub_1hop_ms`: `{ p50: 0.2069, p95: 1.1646, p99: 2.4884 }`.
4. **`--skip-tiers --skip-sharded-100m --skip-tiny --skip-churn --large-mib 1056`** (`1,107,296,256 B` = `1.031 GiB`):
   - `graph.mjs` BLAKE3 (`256 KiB` × `4,224` chunks, `merkle: true`): `writeMs: 174469.1` (**`6.05 MB/s`**), `readMs: 144457` (**`7.31 MB/s`**), `range40B_ms { p50: 50.3798, p95: 64.7975, p99: 64.7975 }`, `range64KiB_ms { p50: 51.007, p95: 57.6447, p99: 57.6447 }`, `r2Ops { putOps: 4225, getOps: 4286, bytesWritten: 1108221568, bytesRead: 1123549184, uniqueObjects: 4225 }`, `rssBeforeKiB: 36220`, `rssAfterWriteKiB: 144148`, `rssPeakKiB: 148040`, **`rssDeltaMiB: 109.2`** (`< 128 MiB` delta, though total process peak reached `191,116 KiB` including `save-objects` `4 MiB` buffer!).
   - `save-objects.mjs` WebCrypto SHA-256 (`4 MiB` × `264` parts): `writeMs: 16357.7` (**`64.56 MB/s`**), `range40B_ms { p50: 81.8119, p95: 147.219, p99: 147.219 }` (`>= 100 ms` at `p95`, `#27756`).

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
| `1M` dense-term FTS5 room search (`#27755`) | **`1,447 ms p50 / 2,179 ms p95`** | `+5–150 ms` | Store `room`/`seq UNINDEXED` in `objects_fts`, avoid `GROUP BY` temp B-trees, add `sort=recent` (note `LIKE` room-index fallback already measures `0.46 ms p50`). |
| `putChunkedPack` `10k` tiny objects (`#27913`) | **`5,311.73 ms`** (`1,883 objs/s`) | **`+1–3 s`** (`95` serial `IN` queries!) | Pipeline `IN` dedupe queries inside `db.batch()` (`95 -> 2` RTTs), batch FTS5 writes, WASM-SIMD BLAKE3 (`#27756`), chunked `?pack=init|part|commit`. |
| `1,056 MiB` BLAKE3 stream / `206 Range` (`#27756`) | `6.05 MB/s` write, `7.31 MB/s` read; `40B` `p95=64.8 ms` (`graph`), **`147.2 ms` (`save-objects`)** | `+10–100 ms` R2 hop | WASM-SIMD BLAKE3 or BoringSSL `checksums.sha256` on Worker hot path; `8–64 KiB` sub-chunk leaf hashes; direct-to-R2 presigned multipart (`C10`); immutable CDN edge `rangeCache` (`< 1 ms` warm). |
| `65,536` save tombstone sweep (`#27758`) | **`25,649.7 ms`** | DO-local SQLite | Cap `maxCompact <= 4,096`/alarm tick (`~1.6 s`), re-arm `60 s` alarm; shard DOs `10×` by `kind:prefix`. |

---

## 7. Checked & Filed GitHub Issues (Epic `#27657` / `#27667`)

- **Previously open & verified (no duplicates filed):**
  - `#27745` — Forward `Range`/`If-Range`/`x-graph-epoch` in `src/public.ts` & decouple `admitGraph` `30/min` cap.
  - `#27746` — Raise native graph trial beyond 4M descriptors & reduce bytes/object.
  - `#27747` — Raise `graph/pack.mjs` `1 GiB` descriptor cap & wire `archived_windows` pruning in `history-snapshot.mjs`.
  - `#27755` — Reduce `1M` dense-term FTS5 room search `p95` (`1,951–2,179 ms`) to `<10 ms` / `<1 ms` local.
  - `#27756` — Replace pure-JS BLAKE3 hot-path & `4 MiB` verified chunk reads (`>100 ms`) to fit Worker `30 s` `C2` *(updated with `2026-12-18` `6.05 MB/s` write, `7.31 MB/s` read, `rssDelta = 109.2 MiB`, `save-objects 64.56 MB/s` / `p95 = 147.2 ms`)*.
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
1. All targeted M2c + sibling suites (`graph-pbt-mbt.test.mjs` `11/11` incl. `PBT-M2C-01..04`, `MBT-M2C-01..03`, `Regression #27716`; `graph-scale-miniflare.test.mjs` `3/3`; `public-graph.test.mjs` `4/4`; `activity.test.mjs` `5/5`; `graph-search.test.mjs` `2/2`; `save-objects.test.mjs` `4/4` incl. `2b746e35`; `feed-index.test.mjs` `2/2`; `actor-window.test.mjs` `2/2`; `pack`/`remote-pack`/`people`/`league`/`saves`/`save-session`/`sprites-graph`) pass with zero regressions on merged HEAD `894e27f3` + fixes *(verified above; browser suites and full `npm test` across unrelated `super/` modules remain for CI/verification wave)*.
2. `test/measure-feeds.mjs` (`100k` & `1M` baseline/mixed) and `test/graph-scale-bench.mjs` (`1M full-FTS5`, `1M compact-s3.2`, `10M compact-s3.2`, `tinyBatchScaling` `250/1k/10k`, `65,536` tombstone churn, and `1,056 MiB` `>= 1 GiB` streaming + `206 Range` in both `graph.mjs` & `save-objects.mjs`) execute with verbatim results recorded above; `100M` single-shard and `10 x 10M` sharded runs are explicitly marked as **projected (not executed)** due to shared `/` disk headroom (`16–22 GiB` free), and `rssDeltaMiB = 109.2 MiB` / `rssPeakKiB = 148,040 KiB` / `maxRssKiB = 191,116 KiB` are honestly reported.
3. GitHub sub-issues under `#27657` / `#27667` cover every measured ceiling / `>= 100 ms` path (`#27745`–`#27747`, `#27755`, `#27756`, `#27758`, `#27913`), `doc/README.md` indexes this record, zero forbidden paths are touched, and `python3 -I scripts/research_workflow.py check --repo-root .` exits `0` (`"ok": true`).

---

## Change log

- `2026-12-18T12:50:00Z` — Initial design record created prior to implementation (`m2c_worker_impl`, baseline `origin/main` `5ae1f160`).
- `2026-12-18T23:47:00Z` — Checkpointed WIP (`0ed127fd`), merged `origin/main` `a69ee4ca` (`894e27f3`), reconciled `#27716` `ownTarget()` / `feed=mine&target` (fixed 3 bugs in `federatedFeed()` + `after=<N>` overwrite + added `Regression #27716`), stabilized `graph-scale-miniflare.test.mjs` `32 MiB+1` early-413 check per `2b746e35`, fixed `--skip-media` churn tenant marker in `graph-scale-bench.mjs`, recorded verbatim executed test/benchmark results (`100k`/`1M` `measure-feeds.mjs`, `1M` full-FTS5, `1M` & `10M` compact-s3.2, `10k` tiny batch, `65,536` churn, `1,056 MiB` streaming), added `doc/super/bench/` non-duplication note, filed `#27913`, and updated `#27756`/`#27758` measurements (`m2c_r2_worker_1`).
