# Graph Sharding (`1M → 10M → 100M → 1B+`)

- **Status:** `Deep Research Complete`
- **Category:** `topic-concept`
- **Lane:** `lane-4` (`databases-authz-infra`)
- **Tracking Issue(s):** `#27667`, `#28168`, `#28171`, `#28444`, `#20785`
- **Related Entries:** [`cockroachdb-spanner.md`](../software-tools/cockroachdb-spanner.md), [`zanzibar-authzed-spicedb.md`](../software-tools/zanzibar-authzed-spicedb.md), [`turso-libsql.md`](../software-tools/turso-libsql.md), [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md), [`latency-ladder.md`](../crosscutting/latency-ladder.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

**Graph sharding** addresses how to store, update, and traverse directed/labeled property graphs once edge counts outgrow single-file storage budgets, RAM working sets, or single-writer throughput (`1M → 10M → 100M → 1B+` edges). Effective scaling requires a **dual-perspective discipline**: pushing vertical single-shard efficiency to its physical ceiling first (compact adjacency layouts, bloom/prefix filters, LSM/B+-tree tuning) before introducing horizontal partitioning and bounded cross-shard scatter-gather.

## 2. Architecture, Mechanics & Trade-Offs

### 2.1 Partitioning Strategies: Edge-Cut vs. Vertex-Cut

- **Edge-Cut (Vertex Partitioning)**: Assigns each vertex (and its outgoing adjacency list) to one shard via hash (`hash(subject_id) % N`) or range partitioning.
  - _Strength_: 1-hop local lookups (`subject → edges`) stay single-shard with zero network fan-out.
  - _Weakness_: **Supernodes** (celebrity users, global tags, popular rooms with millions of incident edges) create severe shard hot-spotting and skew.
- **Vertex-Cut (Edge Partitioning)**: Splits a high-degree vertex's edges across multiple shards (replicating vertex metadata).
  - _Strength_: Balances storage and write throughput for power-law graphs.
  - _Weakness_: Every multi-hop traversal or global degree query requires cross-shard fan-out and replica synchronization.
- **Hybrid / Epoch-Fenced Sharding**: Hash-partition normal subjects by vertex ID while isolating or sub-sharding supernodes (e.g., `(subject_id, bucket)` composite keys) and fencing shard topology changes with monotonic epoch numbers.

### 2.2 Storage Engine Mechanics: B+-Tree vs. LSM-Tree at 100M–1B Edges

- **B+-Trees (SQLite, PostgreSQL)**: Excellent point-lookup and ordered-range read latency (`sub-ms` when upper index levels sit in page cache), simple single-file operational model, but random-key inserts at 100M+ rows suffer write amplification and page splits when working sets exceed RAM.
- **LSM-Trees (RocksDB, Pebble in CockroachDB, Scylla/Cassandra)**: Sequential WAL + sorted-string-table (SST) compaction sustains high random-write ingestion at 1B+ edges, at the cost of read amplification (mitigated by per-SST Bloom filters) and compaction tail-latency spikes.

### 2.3 Cross-Shard Global Feeds & K-Way Merge Tail Latency

- Global time-ordered queries ("latest 50 events across all shards") cannot avoid fan-out unless a dedicated global index exists.
- Naive scatter-gather across $N$ shards suffers **tail-latency amplification**: the p99 of waiting for all $N$ shards approaches $1 - (1 - 0.01)^N$ (e.g., ~9.6% probability of hitting a p99 straggler across 10 shards).
- **Mitigation**: Maintain a narrow **preordered feed head** per shard, fetch bounded lookahead pages (`k`-way min-heap merge with opaque per-shard cursor watermarks), and apply request hedging or stale-while-revalidate caches where strict real-time ordering is unnecessary.

### 2.4 Measured Benchmarks & Verified Baselines

- **Verified repo M2c SQLite/D1 fixtures (`doc/super/recovery-scale.md`, `doc/2026-12-18T12-50-00Z_design_m2c_graph_scaling/`)**:
  - Single SQLite file (`100,050,000` rows): `18.42 GB` (exceeds `10 GB` per-file D1/DO budget); recent feed p50/p95/p99 = `0.389 / 7.880 / 125.247 ms`.
  - Ten shards (`10M` rows each): `17.70 GB` total (`1.648 GiB` avg/shard, fits comfortably under `10 GB` cap); recent feed p50/p95/p99 = `1.619 / 3.792 / 128.848 ms`.
- **Verified repo `id-store` 100M-edge fixture (`doc/2026-12-19T14-54-47Z_design_bench_scale_sharding/`)**: `3.89 GB` compact footprint, page p95 `0.065 ms`; `GraphIndex`/`dfs_join` optimizations cut `scan_50x_ms` by `-36.0%` and `join_20x_ms` by `-21.9%`.

## 3. State of the Art, Prior Art & Failure Modes

### Comparable Architectures

- **Native Distributed Graph DBs (Neo4j Fabric, Memgraph, Kuzu embedded, JanusGraph)**: First-class Cypher/GQL query planners; however, distributed native graph engines frequently struggle with cross-shard multi-hop latency unless the graph fits in RAM or partitions cleanly by tenant.
- **Multi-Model Distributed SQL (Google Spanner Graph, CockroachDB)**: Combines automatic range sharding, Paxos/Raft ACID transactions, and (in Spanner Graph) native Cypher traversals over relational tables with zero ETL — eliminating dual-write sync bugs at the cost of higher infrastructure complexity and cloud/licensing lock-in.
- **Sharded SQLite (Cloudflare D1 / Durable Objects, Turso/libSQL, Vitess/Citus pattern)**: Maximal single-shard simplicity and low cost per tenant/shard, trading automatic cross-shard ACID transactions for explicit application-level routing and bounded merge cursors.

### Verified Failure Modes

1. **Supernode / Skew Collapse**: Unbounded edges on a single hub node blow past single-shard storage/latency budgets even when average shard size is tiny.
2. **Bloom Filter Saturation**: Fixed-size per-subject Bloom filters (`SubjectBloom`) lose selectivity as edge cardinality climbs from 10M to 1B, silently degrading negative lookups into full index scans.
3. **Unbounded Scatter-Gather**: Querying all $N$ shards without strict per-shard limits, preordered heads, or cursor watermarks produces `> 100 ms` p99 tail latency even when p50 is `< 2 ms`.
4. **Resharding Split-Brain**: Moving ranges between shards without monotonic epoch fencing allows stale writers to commit to retired shards.

## 4. Related Entities for Recursive Discovery

- [`cockroachdb-spanner.md`](../software-tools/cockroachdb-spanner.md) — Automatic range sharding, Spanner Graph Cypher over ACID tables, and multi-region consensus trade-offs.
- [`zanzibar-authzed-spicedb.md`](../software-tools/zanzibar-authzed-spicedb.md) — Graph-based ReBAC traversal, Leopard precomputed reachability indexing, and consistent-hash sub-problem caching.
- [`turso-libsql.md`](../software-tools/turso-libsql.md) — Embedded SQLite replicas and per-tenant database-per-shard topologies.
- **Queued for future Lane 4 research**: `graph-databases-neo4j-kuzu-helixdb`, `lsm-vs-btree-storage-engines`, `decentralized-databases-orbitdb-triplit-electric`.

## 5. Primary Citations & Links

- Google Cloud Spanner Graph & Multi-Model Operational Graph Architecture: https://docs.cloud.google.com/spanner/docs/release-notes
- Repo B4c Benchmark & `100M → 1B` Sharding Record: [`doc/2026-12-19T14-54-47Z_design_bench_scale_sharding/bench_scale_sharding.md`](../../../2026-12-19T14-54-47Z_design_bench_scale_sharding/bench_scale_sharding.md)
- Repo M2c Public Graph Scaling & `GRAPH_SHARDS` Epoch Fencing Record: [`doc/2026-12-18T12-50-00Z_design_m2c_graph_scaling/2026-12-18T12-50-00Z_design_m2c_graph_scaling.md`](../../../2026-12-18T12-50-00Z_design_m2c_graph_scaling/2026-12-18T12-50-00Z_design_m2c_graph_scaling.md)

## Supplemental: Relevance to `developing-today/code`

- Tracked under `#27667`, `#28168` (`1B`-row experiment), and `#28171` (105 GiB chunked streaming).
- **Immediate optimization target**: Narrow preordered feed heads per shard + `k`-way cursor watermark merge to pull 10-shard recent-feed p99 from `128.8 ms` down under `10 ms` (then `< 1 ms`), while monitoring `SubjectBloom` saturation bounds documented in the B4c record.
- **Supernode guard**: Enforce composite `(subject_id, bucket)` sub-sharding or precomputed Leopard-style materialized summaries before global rooms/tags cross `1M` incident edges.
