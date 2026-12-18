# M2c Design: `id-launchpad` Public Graph Scaling, Large R2 Media, Read-Shards & Latency Benchmarks

**Date:** 2026-12-18T12:50:00Z  
**Epic / Tracking:** `#27657`, `#27667` (coordination with `#27692`, `#27690`, `#27678`, `#27686`)  
**Baseline:** `origin/main` = `5ae1f16047cc9c79e5584c77494a9dd9b61c156` (includes PR `#27676` `pkgs/id-explorer/super/` & PR `#27680` `doc/super/granular-breakdown.md`)  
**Owned Files:** `pkgs/id-explorer/src/graph.mjs`, `pkgs/id-explorer/src/save-objects.mjs`, `pkgs/id-explorer/test/measure-feeds.mjs`, `pkgs/id-explorer/test/graph-*.test.mjs`, `pkgs/id-explorer/test/graph-scale-bench.mjs`

---

## 1. Request & Intent

Satisfy Milestone `M2c` (`A2-03`, `A2-04`, `A2-05`, `A2-07`, `A2-08`, `A2-09`, `A1-05`, `A1-09`, `QB-01`, `QB-03`, `QB-04`) under `#27657` and `#27667`:

1. Remove full-object Worker RAM buffering (`C1 = 128 MiB`), `8 MiB` pack / `250` object ingestion walls (`src/graph.mjs`), and `32 MiB` single-object private save caps (`src/save-objects.mjs`) by adding streaming chunked R2 manifests (`>= 1 GiB` capable within `<= 128 MiB` Worker memory), HTTP `206 Partial Content` byte-range reads (`Accept-Ranges: bytes`, `416` out-of-range), and resumable chunked uploads.
2. Support batched tiny-object ingestion (`> 250` objects per pack/batch, content deduplication, D1 `<= 100`-param bounded batches), 2-hop indexed graph traversal (`queryTwoHop` / `?hops=2`), and fix the `searchGraph` selective-room `LIMIT 100` FTS5 bug (`src/graph.mjs:837-843`) plus add keyset cursor pagination.
3. Harden `GRAPH_HISTORY` (`GRAPH_LOG_*`, 1–128 mirrors) and add horizontal `GRAPH_SHARDS` write/read partitioning with epoch fencing (`active | frozen | sealed`) and k-way sorted feed merging without modifying `src/public.ts` or breaking single-DB `readFeed(db, ...)` callers.
4. Fix `save-objects.mjs` permanent tombstone exhaustion at `MAX_OBJECTS = 65,536` (`save_usage.names`) via refcount/retired-safe tombstone compaction while preserving optimistic CAS (`409`), cross-device `reconcile()` grace windows, and existing `test/save-objects.test.mjs` contracts.
5. Produce real `1M -> 10M -> 100M` single-shard & `10 x 10M` sharded SQLite benchmarks plus `>= 1 GiB` streaming & `65,536` churn benchmarks strictly separating `local_compute_us`, `sqlite_local_ms`, `miniflare_local_ms`, and modeled WAN RTT (`C26`), and file GitHub sub-issues for every measured ceiling or `>= 100 ms` path.

---

## 2. Observed Baseline Bounds & Gaps (`origin/main` `5ae1f160`)

| Surface & Location | Current Bound / Defect | Impact |
|---|---|---|
| `src/graph.mjs:11,148-155,425-445,923` | `MAX_PACK = 8 MiB`, `MAX_OBJECTS = 250`, full `arrayBuffer()` buffering | Cannot ingest `> 250` objects/call or stream `>= 128 MiB` without hitting Worker `C1` `128 MiB` RAM cap; `?blob=` returns `200` full body only (no `206 Range`). |
| `src/graph.mjs:837-843` | FTS5 inner subquery `LIMIT 100` runs before `AND e.room = ?` | Drops valid room hits whenever `> 100` higher-BM25 matches exist in other rooms; no search pagination cursor (`next: null`). |
| `src/graph.mjs:787-801` | 1-hop `adjacencyQuery` only | No indexed 2-hop join or cycle-guarded pagination endpoint. |
| `src/graph.mjs:737-752` | `checkMirror` queries primary `events WHERE seq IN (?,?)` | Prevents pruning old events from primary D1 `GRAPH` below `10 GB` (`C15`) unless primary carries sealed boundary anchors. |
| `src/graph.mjs` (writes) | Single writable `env.GRAPH` D1 DB (`C15 = 10 GB`, `C16 = ~1k qps`) | No horizontal write sharding (`GRAPH_SHARDS`) across D1 databases or composite cross-shard feed cursors. |
| `src/save-objects.mjs:9,130-161` | `maxObject = 32 MiB`, `256 MiB/min` rate cap, `remove` never decrements `save_usage.names` (`65,536`) | Deleting `65,536` timestamped keys (`super/history.mjs`, `super/sdk.mjs`) permanently bricks owner saves with `413`; no chunked `> 32 MiB` uploads or `206 Range`. |
| `src/public.ts:66-74,306` (read-only) | `admitGraph` `30/min` cap; strips `Range` & `If-Range` on signed-in requests | Requires `?range=`/`?offset=&length=` & `c.range` fallback in `M2c` until `M2a`/`M5` forwards `Range` & raises/splits chunked upload rate limit in `public.ts`. |
| `graph/pack.mjs:57` (read-only) | `file.size <= (1 << 30)` (1 GiB) on pack file descriptors | Large `>= 1 GiB` files use `id.blob/v1` / `id.file-tree/v1` chunk manifests whose descriptor size is the compact manifest size (`<< 16 MiB`) while `blob_manifests.byte_len` holds arbitrary safe-integer sizes. |

---

## 3. Initial Design Approach & Key Decisions

### 3.1 Large R2 Streaming & Verified Chunk Manifests (`src/graph.mjs`)
- **Schema:** Add `blob_manifests`, `blob_chunks`, `graph_uploads`, `graph_upload_parts`, and `archived_windows` / `graph_shard_epochs` in `init(db)` (parameterless DDL inside `db.batch()` to preserve test SQLite adapter compatibility in `test/activity.test.mjs` and `test/measure-feeds.mjs`).
- **`putLargeGraphBlob(db, bucket, source, options)`:**
  - Streams `Uint8Array | ReadableStream | AsyncIterable` in bounded `chunkBytes` (`1 KiB .. 8 MiB`, default `256 KiB`; `<= 1 MiB` when `buildFileTree: true` for `super/segments.mjs` `id.file-tree/v1` compatibility).
  - Computes incremental whole-file BLAKE3 via `blake3.create()` (`O(1)` memory) and per-chunk BLAKE3 via `digest(chunk)`.
  - Writes chunks to `GRAPH_BLOBS` (`public/v1/<chunkHash>`) with bounded concurrency (`<= 4` in flight per `C4 = 6`), or native `bucket.createMultipartUpload` when `typeof bucket.createMultipartUpload === "function"` and `chunkBytes >= 5 MiB` (while still recording chunk offsets & BLAKE3 hashes in `blob_chunks` for per-chunk range verification!).
  - Inserts `objects`, `blobs`, `blob_manifests`, and `blob_chunks` via multi-row statements (`<= 90` params per `C17 = 100`) in bounded `db.batch()` waves.
- **`parseHttpRange(header, totalSize)` & `getGraphBlobRange(db, bucket, targetIdOrHash, options)`:**
  - Parses RFC 9110 single byte ranges (`start-end`, `start-`, `-suffix`), returning `{ start, end }` or throwing `416` (`Content-Range: bytes */<totalSize>`) / `400`.
  - Seeks overlapping chunks via `O(1)` index math (`idx BETWEEN floor(start/chunkBytes) AND floor(end/chunkBytes)`) or `blob_chunks_range`.
  - Eagerly reads & BLAKE3-verifies the first overlapping chunk (failing closed with `503` before response headers if missing/corrupt), then lazily streams remaining chunks via `ReadableStream.pull()` (`O(chunkBytes)` RAM, safe `<= 128 MiB` Worker heap for `>= 1 GiB`). Falls back safely if a mock `bucket.get` ignores `{ range }`.
- **HTTP `/try/graph/api` Upgrades:**
  - `GET ?blob=<id>`: emits `Accept-Ranges: bytes`, `ETag`, `Content-Length`; honors `Range` header, `If-Range`, and `?range=bytes=...` / `?offset=&length=` query parameters (bridging `src/public.ts:306`); returns `206 Partial Content` (`Content-Range`) or `416`.
  - `?upload=init|part|status|complete|abort`: resumable chunked upload protocol in `graphResponse` with 30-min TTL + `cleanupExpiredUploads(db, bucket)` refcount-safe R2 GC (`NOT EXISTS` in `blob_chunks` and `graph_upload_parts`).

### 3.2 Tiny Objects Batching, 2-Hop Traversal & FTS5 Fix (`src/graph.mjs`)
- **`putChunkedPack(db, bucket, itemsOrPack, options)`:** Deduplicates descriptors and blob hashes (querying existing `blobs` in `<= 90`-param `IN` chunks), auto-promotes `> 4 MiB` blobs to `putLargeGraphBlob`, pre-validates all descriptors/blobs before mutating state (atomic rollback guarantee), writes external blobs at `<= 4` concurrency, and batches SQL inserts safely below D1 `C17` (`<= 80` statements / `<= 90` params).
- **`queryTwoHop(db, nodeId, options)` & `GET ?node=<id>&hops=2`:** Covering index join over `outgoing`/`incoming`/`symmetric_*` with visited-node cycle protection and deterministic keyset `(seq1, seq2)` pagination (`cursor` / `before`).
- **`searchGraph` FTS5 Fix:** Eliminates the inner `LIMIT 100` pre-room-filter bottleneck by joining `events e_f ON e_f.id = objects_fts.oid` with `CREATE INDEX IF NOT EXISTS events_room_id ON events(room, id, seq)` and `objects o ON o.id = objects_fts.oid` directly in the FTS5 query, plus keyset `(rank, seq)` cursor pagination (`next: string | null`).

### 3.3 `GRAPH_HISTORY` & Optional `GRAPH_SHARDS` Partitioning (`src/graph.mjs`)
- **`GRAPH_HISTORY`:** Preserves exact `1..128` `GRAPH_LOG_*` semantics and adds `archived_windows` fallback lookup in `checkMirror` so future primary pruning does not break historical seal verification while still failing closed (`503`) on boundary mismatch.
- **`GRAPH_SHARDS`:** Zero edits to `src/public.ts` and zero impact when `env.GRAPH_SHARDS` is unset. Export `resolveGraphShard(env, keyOrRoom, options)` (room overrides + FNV-1a routing + `active | frozen | sealed` state + `expectedEpoch` fencing) and `federatedFeed(env, p, viewer)` (1-shard lookup for room feeds; `<= 4` concurrent scatter-gather + k-way heap merge with composite per-shard watermark `cursor` for `recent`/`mine`/`target`).

### 3.4 Private Saves `> 32 MiB`, HTTP `206` & Safe Tombstone Compaction (`src/save-objects.mjs`)
- **Chunked R2 Saves:** Add `save_chunks` (opaque UUID `chunk_key`, `refcount`, `expires`), `save_parts`, and `save_uploads` tables. Add `op: "upload_init" | "upload_part" | "upload_commit" | "upload_abort" | "upload_status"` up to `maxChunkedObject = 2 GiB` and explicit `maxChunkedTotal = 5 GiB` (keeping legacy `maxObject = 32 MiB` and `maxTotal = 512 MiB` intact for `save-objects.test.mjs`). Separate R2 chunked streaming byte rate (`4 GiB/min`) from inline SQLite `save_bodies` rate (`256 MiB/min`).
- **`Range` (`206`) & Streaming Reads:** Honor `Range` header, `If-Range`, and `c.range` in `op: "read"` (and `GET`/`HEAD` when `sec-fetch-site: same-origin` / `origin` + `x-id-save` are present, keeping plain unsigned `GET /try/store/saves` returning `405` per `save-objects.test.mjs:39`).
- **Tombstone Compaction & Alarm Hygiene:** Add partial index `save_heads_gc ON save_heads(deleted, updated) WHERE deleted = 1`. Compact only tombstones where `deleted = 1 AND updated <= now - max(MIN_REPLAY_GRACE_MS, graceMs)` AND `NOT EXISTS` in `save_parts` AND `NOT EXISTS` in `save_retired`, decrementing `save_usage.names` and `save_usage.bytes` atomically. Reject phantom `remove` with `base: null` on nonexistent keys (`404`). Trigger emergency compaction in `fits()` under `maxNames`/`maxTotal` pressure, and keep `TOMBSTONE_ALARM_THRESHOLD = 16` so `save-objects.test.mjs:203` (`1` removed item + `sweepSaves`) continues to delete the alarm while churn `>= 16` retains `min(nextRetired, nextGc)` alarms (including for inline deletes) until swept.

---

## 4. Acceptance Criteria (**Verified when:**)

**Verified when:**
1. All existing `pkgs/id-explorer/test/*.test.mjs` suites (specifically `public-graph.test.mjs`, `graph-search.test.mjs`, `save-objects.test.mjs`, `activity.test.mjs`, `pack.test.mjs`, `remote-pack.test.mjs`, `people.test.mjs`, `league.test.mjs`, `sprite-studio.mjs` non-browser) pass with zero regressions in the isolated worktree (`npm test`).
2. All 4 new seeded PBT suites (`PBT-M2C-01..04`, `>= 1000` trials total) and 3 MBT suites (`MBT-M2C-01..03`) plus live Miniflare `workerd` end-to-end tests (`graph-*.test.mjs`) pass with explicitly named oracles.
3. `test/measure-feeds.mjs` and `test/graph-scale-bench.mjs` execute real local `node:sqlite` measurements across `1M`, `10M`, and `100M` rows (single-shard `100M` AND `10 x 10M` `GRAPH_SHARDS`), `>= 1 GiB` streaming upload/read/`206 Range` with `maxRssKiB < 131072` (`< 128 MiB` delta / bounded worker stream), FTS5 selective-room search, and `65,536` save tombstone churn, publishing verbatim JSON/Markdown results separating `local_compute_us`, `sqlite_local_ms`, `miniflare_local_ms`, and modeled Cloudflare metro/WAN RTT (`C26`).
4. Real GitHub sub-issues under `#27667` / `#27657` are filed for every newly measured ceiling or `>= 100 ms` path (with deferral filing note and `10x` / `<10 ms` / `<1 ms` remediation plan), `doc/README.md` indexes this record under `## Recent design records`, and `python3 -I scripts/research_workflow.py check --repo-root .` exits `0` (`"ok": true`).

---

## Change log

- `2026-12-18T12:50:00Z` — Initial design record created prior to implementation (`m2c_worker_impl`, baseline `origin/main` `5ae1f160`).
