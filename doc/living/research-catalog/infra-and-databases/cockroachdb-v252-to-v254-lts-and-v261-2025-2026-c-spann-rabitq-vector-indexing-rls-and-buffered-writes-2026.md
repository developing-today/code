---
slug: cockroachdb-v252-to-v254-lts-and-v261-2025-2026-c-spann-rabitq-vector-indexing-rls-and-buffered-writes-2026
title: "CockroachDB v25.2–v25.4 LTS & v26.1 (Jun 2025 – Nov 2026): GA C-SPANN + RaBitQ Distributed Vector Indexing, Row-Level Security, Buffered Writes & Support Lifecycle"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - cockroachdb-v254-c-spann-vector-and-rls-vs-pgvector-for-super.md
  - google-cloud-spanner-graph-iso-gql-2025-to-nov-2026-path-patterns-graphrag-and-querydata-nl-to-gql-2026.md
---

# `CockroachDB` `v25.2`–`v25.4` LTS & `v26.1` (Jun 2025 – Nov 2026): GA `C-SPANN` + `RaBitQ` Distributed Vector Indexing, Row-Level Security, Buffered Writes & Support Lifecycle

## Summary

Across **`CockroachDB v25.2`** (Jun 2025), **`v25.4` LTS** (Nov 3, 2025; supported through May 2028), and **`v26.1`** (2026), Cockroach Labs turned distributed SQL into a hybrid transactional + vector engine via **`C-SPANN`** (generally available in `v25.4`), pairing disk-backed partitioned ANN search with **`RaBitQ`** quantization so billions of vectors remain incrementally fresh without replicating multi-GB in-memory HNSW graphs onto every SQL pod. Alongside **`C-SPANN`**, `v25.2`–`v25.4` shipped **GA Row-Level Security (RLS)**, **Buffered Writes**, hotspot observability, and up to `4x` faster backup restores.

## Architecture & Evolution

- **`C-SPANN` (`SPANN` + `SPFresh` + `RaBitQ`)**:
  - Standard in-memory HNSW indexes force every transient SQL node in a distributed/serverless cluster to hold a multi-GB graph in RAM and rebuild it on pod churn.
  - `C-SPANN` adapts Microsoft's disk-based `SPANN` and incremental-update `SPFresh` algorithms onto CockroachDB's range-partitioned KV layer, using **`RaBitQ`** compression to shrink index footprint and background build overhead while bounding serial network round-trips to low tens of milliseconds.
- **Enterprise Multi-Tenant & Ops Upgrades (`v25.2` -> `v25.4` LTS -> `v26.1`)**:
  - **Row-Level Security (GA)**: Enforces per-user/per-role row visibility directly inside the SQL engine.
  - **Buffered Writes**: Bundles transactional writes under the hood to cut round-trips and hardware overhead.
  - **Lifecycle Anchors**: `v25.4` LTS (Nov 3, 2025; `25.4.21` Nov 2026; maintenance to May 2027, EOL May 3, 2028) is the stable self-hosted/cloud anchor alongside `v26.1.x`.

## Design Trade-Offs & Failure Modes

- **Disk-Based Distributed Latency vs. Single-Node In-Memory HNSW**: `C-SPANN` targets low tens of milliseconds with transactional freshness and geo-placement—if a workload strictly needs sub-millisecond in-memory ANN on `<10M` vectors, a single-node `PostgreSQL` + `pgvector` or dedicated Qdrant node is simpler and cheaper.
- **Commercial License Constraints**: Verify CockroachDB's source-available Enterprise / BSL-style licensing terms before deploying self-hosted clusters in commercial SaaS versus Apache-2.0 / PostgreSQL alternatives (`CloudNativePG`).

## Cross-Platform, Wasm & Android Implications

- PostgreSQL wire-protocol compatible (`sqlx`/`tokio-postgres` in Rust), running on Linux/Kubernetes bare-metal or managed CockroachDB Cloud (AWS/GCP).

## Concrete Relevance to `developing-today/code`

- **Hybrid SQL + Vector Evaluation**: Compare **[`CockroachDB v25.4` (`C-SPANN` + RLS) vs. `CloudNativePG` + `pgvector` for `Super`](cockroachdb-v254-c-spann-vector-and-rls-vs-pgvector-for-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `v25.2` release (Jun 3, 2025; GA RLS, preview Buffered Writes & `C-SPANN`), `C-SPANN` architecture (`SPANN`/`SPFresh` + `RaBitQ` disk-based distributed ANN), `v25.4` LTS release (Nov 3, 2025; GA vector indexing, EOL May 3, 2028), and `v26.1.8` (2026) are verified from `cockroachlabs.com`, `docs.cockroachlabs.com`, and `ciopages.com`.
- **Vendor Claim Attribution**: `50%` throughput gains and `4x` faster restore speeds are Cockroach Labs' published release claims; validate on target schemas and NVMe hardware.

## Primary Citations

- [CockroachDB Docs — What's New in `v25.4` LTS (GA Vector Indexing, Nov 3, 2025)](https://docs.cockroachlabs.com/docs/releases/v25.4)
- [Cockroach Labs Blog — Introducing `C-SPANN` (`SPANN`/`SPFresh` + `RaBitQ`) Distributed Vector Indexing (Jun 4, 2025)](https://www.cockroachlabs.com/blog/distributed-vector-indexing-cockroachdb/)
- [Cockroach Labs Blog — `CockroachDB 25.2`: GA RLS, Buffered Writes & Performance (Jun 3, 2025)](https://www.cockroachlabs.com/blog/cockroachdb-252-performance-vector-indexing/)
- [CIOPages — `CockroachDB` `v25.4` LTS & `v26.1` Support / EOL Tracker (Nov 27, 2026)](https://www.ciopages.com/trackers/end-of-support/cockroachdb)
