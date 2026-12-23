---
slug: cspann-distributed-vector-indexing
title: "C-SPANN: Sharding-Compatible Hierarchical Vector Indexing on Distributed KV Ranges"
category: topics-concepts
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - ../software-tools/cockroachdb-26-cspann-distributed-sql-rls.md
  - graph-sharding-100m-to-1b.md
---

# C-SPANN: Sharding-Compatible Hierarchical Vector Indexing on Distributed KV Ranges

## Starter Summary

**C-SPANN** is CockroachDB's distributed approximate nearest-neighbor (ANN) vector indexing architecture introduced in `v25.2` and evolved through `v26.x`. Designed to avoid central coordinators and large RAM-resident HNSW graphs, C-SPANN organizes vectors into a shallow hierarchical partition tree (3 levels for 1M vectors; 5 levels for 10B vectors) mapped directly onto splittable key-value ranges, with prefix-column partitioning for multi-tenant isolation and vector quantization claiming up to 94% index size reduction.

## Key Questions for `r2` Promotion

1. **Partition Split & Drift Mechanics**: How does C-SPANN handle online centroid drift, partition splitting/merging, and delete tombstones without full index rebuilds?
2. **Quantization & Recall Trade-Offs**: What quantization scheme (PQ, SQ, RaBitQ/binary) delivers the claimed 94% footprint reduction, and what is the measured recall@10 vs. p99 latency curve on 1,536-dim embeddings?
3. **Comparison to ScaNN / DiskANN / HNSW**: How does C-SPANN compare against AlloyDB ScaNN adaptive filtering and DiskANN/Vamana for multi-tenant filtered ANN search?
4. **Applicability to `id` / `atlas`**: Can a similar range-partitioned hierarchical index pattern be applied over SQLite/Turso or RocksDB/Pebble for local-first or edge vector search?

## Primary Citations

- [Real-Time Indexing for Billions of Vectors with CockroachDB (C-SPANN)](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)
