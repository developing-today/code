# Graph Sharding (`1M → 10M → 100M → 1B+`)

- **Status:** `Active Baseline` (Refreshed in Lane 4 `b010`)
- **Category:** `topic-concept`
- **Tracking Issue(s):** `#20785`, `#27667`, `#28168`, `#28171`, `#28444`
- **Related Entries:** [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md), [`cockroachdb-multi-region-pebble-survival-goals.md`](../software-tools/cockroachdb-multi-region-pebble-survival-goals.md), [`falkordb-graphblas-sparse-matrix-graph-engine.md`](../software-tools/falkordb-graphblas-sparse-matrix-graph-engine.md), [`STATUS-lane4-b010.md`](../STATUS-lane4-b010.md)
- **Last Updated:** `2026-12-21`

## 1. Overview

Dual-perspective scaling methodology evaluating both **vertical single-shard capacity** (pushing one SQLite/index file to 100M+ rows) and **horizontal sharding** (partitioning across N shards with bounded cursor merge) whenever storage or tail latency approaches a hard cap.

## 2. Architecture / Mechanics / Specification

- Measured compact M2c fixtures (`doc/super/recovery-scale.md`):
  - Single SQLite file (`100,050,000` rows): `18.42 GB` (exceeds `10 GB` per-file D1/DO budget), recent feed p50/p95/p99 `0.389 / 7.880 / 125.247 ms`.
  - Ten shards (`10M` rows each): `17.70 GB` total (`1.648 GiB` avg/shard, fits under `10 GB` cap), recent feed p50/p95/p99 `1.619 / 3.792 / 128.848 ms`.
- Synthesized 100M-edge fixture in `id-store`: `3.89 GB`, page p95 `0.065 ms`.
- **Super-Node Mitigation**: High-degree hub entities (viral tags, shared reference nodes, global session logs) degrade adjacency-list traversals by orders of magnitude across shards unless partitioned into logical sub-groups or represented via sparse-matrix / pre-aggregated degree indices.

## 3. State of the Art & Prior Art

Comparable to Vitess, Citus, CockroachDB `REGIONAL BY ROW` range partitioning, RocksDB/Pebble LSM sharding, and FoundationDB. Strengths: keeps hot reads fast and per-shard backups bounded. Limits: global recent-feed fan-out merge tail latency (>100 ms p99) requires preordered per-shard heads and bounded lookahead (`#28168`), and cross-shard uniqueness checks mirror CockroachDB's multi-region unique-index penalty unless keys are shard-prefixed or UUID-based.

## 4. Related Entities for Recursive Discovery

- LSM-tree (Pebble/RocksDB) vs. B+-tree (SQLite) write amplification at 100M+ edges
- K-way heap merge with cursor watermarking
- GraphBLAS sparse adjacency matrices for super-node multi-hop traversals (`FalkorDB`)

## Supplemental: Relevance to `developing-today/code`

- Tracked under `#27667`, `#28168` (`1B`-row experiment), and `#28171` (105 GiB chunked streaming).
- Next concrete optimization: narrow preordered feed head per shard to pull p99 under `10 ms`, then `1 ms`, and monitor node degree distribution to catch super-node skew early.
