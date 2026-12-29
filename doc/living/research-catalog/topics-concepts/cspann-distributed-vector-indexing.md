---
slug: cspann-distributed-vector-indexing
title: "C-SPANN: Sharding-Compatible Hierarchical Vector Indexing on Distributed KV Ranges"
category: topics-concepts
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-03-28"
related_items:
  - ../software-tools/cockroachdb-26-cspann-distributed-sql-rls.md
  - ../software-tools/cockroachdb-spanner.md
  - ../software-tools/turso-libsql.md
  - graph-sharding-100m-to-1b.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
  - ../crosscutting/latency-ladder.md
---

# C-SPANN: Sharding-Compatible Hierarchical Vector Indexing on Distributed KV Ranges

## 1. Executive Summary & Positioning

**C-SPANN** (CockroachDB Scalable Partitioned Approximate Nearest Neighbor) is CockroachDB's native distributed vector indexing architecture, introduced in `v25.2` and expanded through `v26.x`. Rather than bolting an in-memory Hierarchical Navigable Small World (HNSW) graph onto a distributed SQL database, C-SPANN adapts Microsoft Research's **SPANN** (NeurIPS 2021) disk-first inverted-partition paradigm directly onto CockroachDB's Raft-replicated, range-splittable key-value (KV) storage layer.

The core architectural insight is that distributed SQL clusters cannot safely assume every node holds gigabytes of warm RAM-resident graph pointers, nor can they tolerate multi-hop random network traversals per query. By mapping a shallow hierarchical centroid tree (3 levels for 1M vectors; 5 levels for 10B vectors) onto ordered KV ranges and supporting leading **prefix columns** (`(crdb_region, user_id, embedding)`), C-SPANN aligns vector search with transactional ACID guarantees, multi-tenant isolation, and geo-locality.

## 2. Historical Evolution: From SPANN (2021) to C-SPANN (`v25.2`–`v26.x`)

1. **Single-Node SSD-First ANN (`DiskANN`, 2019; `SPANN`, 2021)**: Microsoft Research demonstrated with [DiskANN/Vamana (NeurIPS 2019)](https://www.microsoft.com/en-us/research/publication/diskann-fast-accurate-billion-point-nearest-neighbor-search-on-a-single-node/) and [SPANN (NeurIPS 2021)](https://www.microsoft.com/en-us/research/publication/spann-highly-efficient-billion-scale-approximate-nearest-neighbor-search/) that billion-scale ANN search (`SPACEV1B`, 1B vectors) can reach ~90% recall@1/recall@10 in ~1 ms on a single node using ~32 GB RAM (~10% of raw vector memory) by keeping only centroids in memory and storing balanced posting lists on SSD.
2. **Distributed SQL Adaptation (CockroachDB `v25.2`, 2025)**: CockroachDB adapted SPANN's balanced posting lists into C-SPANN, eliminating single-leader coordination and storing the entire centroid hierarchy and posting partitions inside CockroachDB's persistent KV ranges. For `pgvector` syntax compatibility, CockroachDB accepts `USING hnsw` in `CREATE INDEX` while aliasing it under the hood to `cspann` ([CockroachDB v25.2 Release Notes](https://docs.cockroachlabs.com/docs/releases/v25.2); [CREATE INDEX Docs](https://docs.cockroachlabs.com/docs/stable/create-index)).
3. **Production AI & Multi-Tenant Integration (`v26.x`, 2026)**: Ecosystem integrations (such as LangChain and LangGraph checkpointing) paired C-SPANN with CockroachDB full-text search for hybrid scoring (`alpha` weighting between vector similarity and FTS) and namespace/prefix-column multi-tenancy ([CockroachDB LangChain Blog](https://www.cockroachlabs.com/blog/agent-development-cockroachdb-langchain/)).

## 3. Architecture, Protocols & State Model

### 3.1 Six Architectural Invariants for Distributed SQL Vector Search

Cockroach Labs' engineering post on C-SPANN ([Real-Time Indexing for Billions of Vectors with CockroachDB](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)) defines six invariants that rule out monolithic RAM-resident HNSW graphs:

- **No central coordinator**: Any SQL gateway node serves reads and writes without routing through a single index leader.
- **No large in-memory structures**: Index state lives in persistent KV storage (only the tiny root partition is opportunistically cached), eliminating multi-minute warm-up times in serverless or scale-to-zero deployments.
- **Minimal network hops**: A 3-level tree at 1M vectors and 5-level tree at 10B vectors bounds cross-node RPC depth to a small, predictable fan-out instead of O(log N) pointer-chasing hops across random Raft ranges.
- **Sharding-compatible KV layout**: Centroid partitions and posting entries serialize into contiguous KV key ranges that split, merge, and rebalance via standard Raft range mechanics.
- **Hot-spot avoidance**: Balanced partition splitting distributes insert and query load across cluster nodes rather than hammering a single graph entry point.
- **Incremental online updates**: Inserts and deletes update partitions in real time within SQL transactions (`SERIALIZABLE` or `READ COMMITTED`) without blocking queries or requiring offline rebuilds.

### 3.2 Hierarchical Partitioning, Boundary Replication & Query Pruning

Drawing from the SPANN foundation ([SPANN NeurIPS 2021 PDF](https://proceedings.neurips.cc/paper/2021/file/299dc35e747eb77177d9cea10a802da2-Paper.pdf)):

- **Balanced Clustering & Online Splitting**: Posting lists are bounded in length to cap per-query I/O variance. When inserts push a partition past its split threshold, C-SPANN splits the partition locally and promotes updated centroids upward, avoiding global k-means re-clustering.
- **Boundary-Vector Duplication (Closure Assignment)**: Vectors lying near the Voronoi boundary between clusters (`Dist(x, c_ij) <= (1 + eps1) * Dist(x, c_i1)`) can be assigned to multiple adjacent partitions so recall does not collapse along cluster edges, while interior vectors retain a single copy.
- **Query-Aware Dynamic Pruning**: Rather than probing a fixed `k` posting lists on every query, search dynamically expands only centroids within a relative distance factor (`Dist(q, c_ij) <= (1 + eps2) * Dist(q, c_i1)`), saving disk/network reads on "easy" queries while expanding beam width on ambiguous queries.

### 3.3 Prefix-Column Multi-Tenancy & Geo-Locality

Multi-tenant AI workloads rarely search a global embedding space; searching across tenant boundaries is both wasted work and a security leak risk. C-SPANN supports leading **prefix columns** directly in the vector index key:

```sql
CREATE TABLE photos (
  id UUID PRIMARY KEY,
  user_id UUID NOT NULL,
  embedding VECTOR(1536),
  VECTOR INDEX (user_id, embedding)
);

SELECT id FROM photos
WHERE user_id = $1
ORDER BY embedding <-> $2
LIMIT 10;
```

Combining `crdb_region` and `user_id` as prefix columns partitions the C-SPANN tree by both geographic locality and tenant ownership, keeping a tenant's embeddings pinned to their regional Raft ranges and preventing cross-tenant candidate leakage.

## 4. Comparative Landscape: C-SPANN vs. SPANN, DiskANN, ScaNN & HNSW

| Index Architecture                  | Storage Tier                                                      | Distributed Sharding                                      | Multi-Tenant / Filtered Search                                                                                                                               | Online Updates & Rebuilds                                                         | Key Trade-Off                                                                             |
| ----------------------------------- | ----------------------------------------------------------------- | --------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------- |
| **C-SPANN (CockroachDB)**           | Persistent KV ranges (Pebble/Raft); root cached                   | Native automatic range split/merge across nodes & regions | Leading prefix columns (`region`, `tenant_id`) isolate sub-trees                                                                                             | Incremental transactional inserts/deletes; no full rebuilds                       | Higher p50 than pure RAM HNSW due to KV range reads; ideal for distributed ACID SQL       |
| **SPANN / SPTAG (Microsoft)**       | Hybrid: centroids in RAM (~10%), posting lists on NVMe SSD        | Single-node primary; manual sharding                      | Post-filtering or external partition routing                                                                                                                 | Offline/batch balanced clustering primary                                         | Exceptional single-node QPS/GB (~1 ms at 90% recall@10 on SPACEV1B)                       |
| **DiskANN / Vamana (Microsoft)**    | Compressed PQ vectors in RAM; full vectors + Vamana graph on SSD  | Single-node workstation (~64 GB RAM for 1B vectors)       | Filtered-DiskANN extensions                                                                                                                                  | Dynamic FreshDiskANN variants exist; base Vamana is 2-pass batch                  | 95%+ 1-recall@1 under 5 ms on local NVMe; poor fit for network-attached KV ranges         |
| **ScaNN (Google Cloud AlloyDB AI)** | Partitioned tree + anisotropic quantization in PostgreSQL/AlloyDB | AlloyDB primary + read pools                              | [Adaptive filtering](https://docs.cloud.google.com/alloydb/docs/ai/adaptive-filtering) switches dynamically between bitmap pre-filter and inline vector scan | Online updates with up to 10x faster index build vs. pgvector HNSW (vendor claim) | Best-in-class SQL predicate selectivity switching; tied to AlloyDB managed PostgreSQL     |
| **HNSW (`pgvector` / Qdrant)**      | Primarily RAM-resident multi-layer proximity graph                | Manual sharding / collection routing                      | Pre/post-filtering or payload-aware graph edges                                                                                                              | Fast online inserts; deletes leave tombstones requiring vacuum/rebuild            | Lowest single-node latency, but high RAM cost, slow cold warm-up, and poor Raft-range fit |

## 5. Failure Modes, Performance Bottlenecks & Operational Risks

1. **Centroid Drift & Tombstone Accumulation**: Although CockroachDB reports that C-SPANN adapts dynamically from an empty table without needing full rebuilds, heavily skewed temporal inserts (e.g., streaming daily news embeddings) or bulk tenant deletes can leave sparse partitions or stale centroids until split/merge compaction catches up.
2. **Boundary Duplication Write Amplification**: Replicating boundary vectors across neighboring posting lists boosts recall@10 but increases write amplification and Raft log replication bandwidth on high-churn embedding columns.
3. **Non-Prefix Metadata Filters**: Prefix columns (`WHERE tenant_id = $1`) prune cleanly at the KV range level, but arbitrary low-selectivity secondary predicates (`WHERE created_at > $2 AND status = 'active'`) do not benefit from prefix isolation and can suffer recall drop under post-filtering unless combined with adaptive pre-filtering or over-fetching.
4. **Cross-Range Tail Latency**: On multi-region clusters, if a query lacks a locality prefix (`crdb_region`), probing leaf partitions scattered across distant Raft leaseholders multiplies p99 latency by WAN RTTs.

## 6. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - SPANN (NeurIPS 2021) achieves ~90% recall@1 and recall@10 in ~1 ms on billion-scale `SPACEV1B` using ~32 GB RAM (~10% memory footprint) via balanced posting lists, boundary replication, and query-aware dynamic pruning ([SPANN Paper](https://proceedings.neurips.cc/paper/2021/file/299dc35e747eb77177d9cea10a802da2-Paper.pdf)).
  - DiskANN/Vamana (NeurIPS 2019) indexes 1B points on a single 64 GB RAM workstation with SSD storage, achieving 95%+ 1-recall@1 under 5 ms ([DiskANN Paper](https://www.microsoft.com/en-us/research/publication/diskann-fast-accurate-billion-point-nearest-neighbor-search-on-a-single-node/)).
  - CockroachDB `v25.2+` implements `cspann` vector indexes natively in SQL and aliases `USING hnsw` to `cspann` for `pgvector` compatibility ([CockroachDB Docs](https://docs.cockroachlabs.com/docs/stable/create-index)).
  - AlloyDB AI's ScaNN index supports cost-based adaptive filtering that dynamically switches between bitmap-assisted pre-filtering and inline vector scan based on predicate selectivity ([AlloyDB Adaptive Filtering Docs](https://docs.cloud.google.com/alloydb/docs/ai/adaptive-filtering)).
- **Vendor Claims (Requires Independent Benchmarking)**:
  - Cockroach Labs reports up to **94% index size reduction** via quantization/compression, 3-level trees for 1M vectors and 5-level trees for 10B vectors, and near-linear horizontal scaling without needing periodic index rebuilds ([CockroachDB C-SPANN Blog](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)). Exact quantization bit-width (PQ vs. SQ vs. binary/RaBitQ) and independent recall@10 vs. p99 curves on 1,536-dim OpenAI/Gemini embeddings under concurrent transactional writes remain vendor-reported rather than independently audited.
  - Google Cloud reports up to **10x faster index creation** for AlloyDB ScaNN compared to standard PostgreSQL `pgvector` HNSW ([AlloyDB Vector Search Overview](https://docs.cloud.google.com/alloydb/docs/ai/vector-search-overview)).
- **Speculation & Open Design Hypotheses**:
  - Mapping a C-SPANN-like 2-to-3 level balanced posting-list layout onto embedded SQLite/Turso B-trees or local Pebble/RocksDB LSM ranges is architecturally promising for offline-first mobile/Wasm clients, but recall/latency trade-offs under OPFS/IndexedDB page-cache constraints have not yet been benchmarked in this repository.

## 7. Cross-Platform, Wasm & Android Implications

- **Zero-Warmup Edge & Mobile Constraints**: Just as serverless SQL nodes cannot afford gigabytes of RAM-resident HNSW graphs, Android devices (with strict ART/native heap limits and 16 KB page alignment) and browser Wasm sandboxes (constrained to 2–4 GB linear memory and slow cold loads) struggle with in-memory HNSW graphs beyond ~100K–250K 1,536-dim float32 vectors (~600 MB–1.5 GB raw).
- **Range-Partitioned Local Storage**: A 2-level SPANN/C-SPANN posting-list layout stored in SQLite/libSQL (`turso-libsql`) or Pebble/redb keeps only a few thousand quantized centroids in RAM (< 5 MB) and streams 4–16 KB posting pages on demand from local flash or OPFS, giving predictable cold-start latency on Android and Wasm.

## 8. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`id` & `Super` (Multi-Tenant Knowledge & Vault Search)**: Prefix-column vector partitioning (`(workspace_id, vault_id, embedding)`) mirrors `id`'s fail-closed tenant and jurisdiction boundaries ([Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)). For local-first `id` vaults, a 2-level range-partitioned posting index over SQLite/Turso avoids shipping RAM-heavy HNSW indexes to mobile/browser clients while keeping server-side `Super` workspaces scalable on CockroachDB or AlloyDB.
- **`Fleet` (Distributed Agent & Telemetry Memory)**: Stateful `Fleet` worker agents storing episodic embeddings alongside transactional job state can co-locate vectors and ACID checkpoints in a single distributed SQL store (avoiding dual-write drift between Postgres and a standalone vector DB).
- **`Launchpad` & `Roc` (Local Asset & Tool Discovery)**: Local semantic search over `Launchpad` catalog metadata or `Roc` arcade/module registries involves tens of thousands of records—small enough that quantized flat scans or a tiny 2-level SPANN partition table embedded in SQLite gives sub-10 ms retrieval without external daemon dependencies.

## 9. Related Catalog Entries

- [CockroachDB v26.2–v26.4: C-SPANN Distributed Vector Indexing, RLS, and Multi-Region Operations](../software-tools/cockroachdb-26-cspann-distributed-sql-rls.md)
- [CockroachDB & Spanner Architecture](../software-tools/cockroachdb-spanner.md)
- [Turso / libSQL](../software-tools/turso-libsql.md)
- [Graph Sharding (`1M -> 10M -> 100M -> 1B+`)](graph-sharding-100m-to-1b.md)
- [Security & Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)
- [Latency Ladder](../crosscutting/latency-ladder.md)

## 10. Primary Citations

- [Real-Time Indexing for Billions of Vectors with CockroachDB (C-SPANN) — Cockroach Labs (Jun 2025)](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)
- [CREATE INDEX — CockroachDB Stable Docs](https://docs.cockroachlabs.com/docs/stable/create-index)
- [What's New in v25.2 — CockroachDB Docs](https://docs.cockroachlabs.com/docs/releases/v25.2)
- [Agent Development with CockroachDB using LangChain — Cockroach Labs (Feb 2026)](https://www.cockroachlabs.com/blog/agent-development-cockroachdb-langchain/)
- [SPANN: Highly-efficient Billion-scale Approximate Nearest Neighbor Search — Microsoft Research (NeurIPS 2021)](https://www.microsoft.com/en-us/research/publication/spann-highly-efficient-billion-scale-approximate-nearest-neighbor-search/)
- [SPANN NeurIPS 2021 Full Paper PDF](https://proceedings.neurips.cc/paper/2021/file/299dc35e747eb77177d9cea10a802da2-Paper.pdf)
- [DiskANN: Fast Accurate Billion-point Nearest Neighbor Search on a Single Node — Microsoft Research (NeurIPS 2019)](https://www.microsoft.com/en-us/research/publication/diskann-fast-accurate-billion-point-nearest-neighbor-search-on-a-single-node/)
- [Understand Adaptive Filtering in AlloyDB AI — Google Cloud Docs](https://docs.cloud.google.com/alloydb/docs/ai/adaptive-filtering)
- [AlloyDB AI Vector Search Overview — Google Cloud Docs](https://docs.cloud.google.com/alloydb/docs/ai/vector-search-overview)
