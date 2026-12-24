---
slug: cockroachdb-252-to-253-cspann-vector-indexing-rabitq-buffered-writes-and-rls-2026
title: "CockroachDB 25.2–25.3: C-SPANN Distributed Vector Indexing (RaBitQ 94% Compression + Prefix Partitioning), Buffered Writes, WAL Failover & Row-Level Security"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - cockroachdb-cspann-prefix-partitioned-vectors-for-fleet-and-super.md
---

# `CockroachDB 25.2`–`25.3`: `C-SPANN` Distributed Vector Indexing (`RaBitQ` 94% Compression + Prefix Partitioning), Buffered Writes, WAL Failover & Row-Level Security

## Summary

With **`CockroachDB v25.2` and `v25.3`** (Jun–Dec 2025, carrying into 2026), Cockroach Labs solved distributed vector search without RAM-heavy HNSW duplication by introducing **`C-SPANN`**—a disk-backed, coordinator-free vector index adapted from Microsoft `SPANN`/`SPFresh` with **`RaBitQ` compression (94% smaller index footprint)** and **prefix-column per-tenant partitioning** mapped directly onto Raft key-value ranges—alongside GA **Row-Level Security (RLS)**, **WAL failover**, Preview **Buffered Writes**, and up to `4x` faster backup restores.

## Architecture & Evolution

- **`C-SPANN` Distributed Vector Indexing**:
  - **No Central Coordinator & No Multi-GB In-Memory Graph**: Unlike HNSW (which forces every SQL node to hold multi-GB RAM graphs and suffers slow cold starts on serverless pods), `C-SPANN` stores partitions in standard CockroachDB KV ranges that split, merge, and rebalance automatically across nodes.
  - **Shallow Bounded Hops**: 1 million vectors require only **3 levels**; 10 billion vectors require only **5 levels** (root partition cached in RAM), keeping distributed ANN latency in the low tens of milliseconds.
  - **Real-Time Incremental Freshness & `RaBitQ`**: Handles live inserts/deletes without full index rebuilds, using `RaBitQ` quantization (`94%` index-size reduction) + candidate over-fetching to preserve `recall@k`.
  - **Prefix-Column Multi-Tenant Isolation**: Supporting leading prefix columns (`(tenant_id, embedding)`) partitions vector search per user/tenant natively—preventing cross-tenant vector leakage and hot spots.
- **Core OLTP & Operational Upgrades (`25.2`–`25.3`)**:
  - **Row-Level Security (GA)**: Enforces per-role row filtering directly inside SQL alongside table privileges.
  - **WAL Failover & Buffered Writes (Preview)**: Bundles writes to cut latency/hardware requirements and protects against stalled disks; `25.2` also shipped `50%` higher baseline throughput (vendor claim), up to `4x` faster restores, and an updated Kubernetes Operator.

## Design Trade-Offs & Failure Modes

- **Disk-Backed Latency vs. In-Memory Single-Node Vector Engines**: `C-SPANN` targets low-10s-ms distributed durability rather than sub-millisecond in-memory single-node QPS.
- **Licensing & Self-Hosted Cost**: CockroachDB's Enterprise/source-available licensing restricts commercial self-hosting without a license (30-day self-hosted Enterprise trial or CockroachDB Cloud).

## Cross-Platform, Wasm & Android Implications

- Standard PostgreSQL wire protocol (`pgwire`) works seamlessly from Rust (`sqlx`/`tokio-postgres`), Go, TypeScript, and `SpiceDB` datastores.

## Concrete Relevance to `developing-today/code`

- **Multi-Tenant SQL + Vector**: Evaluate **[`CockroachDB` `C-SPANN` prefix-partitioned vectors vs. `Spanner` `ScaNN` & `pgvector`](cockroachdb-cspann-prefix-partitioned-vectors-for-fleet-and-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `C-SPANN` design (`SPANN`/`SPFresh` + `RaBitQ` 94% reduction, 3 levels for 1M / 5 levels for 10B vectors, prefix-column partitioning, KV-range sharding), GA Row-Level Security, WAL failover, Preview Buffered Writes, and Kubernetes Operator update are verified from `cockroachlabs.com/blog/` (Jun–Dec 2025).
- **Vendor Claims**: `50%` throughput jump, `4x` restore speedup, and `5x` resilience vs. Oracle GDD 23ai are Cockroach Labs-published benchmarks.

## Primary Citations

- [Cockroach Labs — Real-Time Indexing for Billions of Vectors (`C-SPANN` & `RaBitQ`, Jun 23, 2025)](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)
- [Cockroach Labs — `CockroachDB 25.2` Release (RLS GA, Buffered Writes, Vector Preview, Jun 3, 2025)](https://www.cockroachlabs.com/blog/cockroachdb-252-performance-vector-indexing/)
- [Cockroach Labs — 2025 Year in Review (`25.3`, WAL Failover, Kubernetes Operator, Dec 15, 2025)](https://www.cockroachlabs.com/blog/2025-benchmarking-building-lasting-systems/)
