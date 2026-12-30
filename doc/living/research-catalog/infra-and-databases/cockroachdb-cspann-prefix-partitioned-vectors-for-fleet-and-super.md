---
slug: cockroachdb-cspann-prefix-partitioned-vectors-for-fleet-and-super
title: "Evaluating CockroachDB C-SPANN Prefix-Partitioned Vectors vs. Spanner ScaNN & pgvector for Fleet & Super"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - cockroachdb-252-to-253-cspann-vector-indexing-rabitq-buffered-writes-and-rls-2026.md
  - cockroachdb-v26-private-repo-shift-dec-2026-pebble-closed-development-and-self-hosted-risk-2026.md
  - spanner-graph-algorithms-ga-dec-2026-iso-gql-scann-and-graphrag-2026.md
  - spanner-graph-vs-postgres-pgvector-for-gcp-credit-workloads.md
---

# Evaluating `CockroachDB` `C-SPANN` Prefix-Partitioned Vectors vs. `Spanner` `ScaNN` & `pgvector` for `Fleet` & `Super`

## Executive Summary

For multi-tenant **`Fleet`** and **`Super`** RAG storage, the vector-indexing decision hinges on **license/cost floor** and **tenant isolation mechanics** rather than raw ANN algorithm theory. **CockroachDB `C-SPANN`** solves distributed, coordinator-free vector search cleanly via `RaBitQ` quantization (94% index reduction) and native `VECTOR INDEX (tenant_id, embedding)` prefix partitioning, but its source-available licensing, closed-repo trajectory ([CockroachDB v26 Private Repo Shift](./cockroachdb-v26-private-repo-shift-dec-2026-pebble-closed-development-and-self-hosted-risk-2026.md)), and Cockroach Continuum cloud pricing floor (~`$203/mo` for 2 vCPU / 100 GB Standard after the 30-day `$400` trial) make it financially unattractive for self-hosted or credit-funded tiers. **Self-hosted PostgreSQL + `pgvector`** remains the `$0`-license baseline up to ~10M vectors (with quantization), while **Google Cloud Spanner `ScaNN`** is the preferred distributed scale-out tier when funded by GCP credits.

## 1. Architecture, History & Evolution

### CockroachDB `C-SPANN` (`v25.2`–`v26.x`)

Introduced in June 2025 ([Cockroach Labs C-SPANN Blog](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)), **`C-SPANN`** adapts Microsoft's disk-backed `SPANN`/`SPFresh` architecture to CockroachDB's Raft-replicated key-value ranges. Rather than pinning multi-GB HNSW graphs in every SQL node's RAM, `C-SPANN` stores centroid hierarchies and posting lists directly in standard KV ranges so they split, merge, and rebalance automatically without a central coordinator. To shrink storage and network I/O, CockroachDB pairs `C-SPANN` with **`RaBitQ` quantization** (reducing index size by 94% while using theoretical error bounds to over-fetch candidates) and exposes **`pgvector`-compatible SQL syntax** (`VECTOR(n)`, `<->` L2 distance) ([CockroachDB Vector Indexes Docs](https://docs.cockroachlabs.com/docs/stable/vector-indexes)).

### Google Cloud Spanner `ScaNN`

Google Cloud Spanner added native Approximate Nearest Neighbor (ANN) search powered by Google Research's **ScaNN** (Scalable Nearest Neighbors) in 2024–2026 ([Spanner ANN Announcement](https://cloud.google.com/blog/products/databases/spanner-now-supports-approximate-nearest-neighbor-search); [Spanner Vector Indexes Docs](https://docs.cloud.google.com/spanner/docs/vector-indexes)). Spanner builds a configurable two-level (`num_leaves`) or three-level (`num_branches` + `num_leaves`) quantized search tree directly inside Spanner's distributed storage, queried via `APPROX_COSINE_DISTANCE()`, `APPROX_EUCLIDEAN_DISTANCE()`, or `APPROX_DOT_PRODUCT()` in both GoogleSQL and PostgreSQL dialects.

### PostgreSQL + `pgvector`

**`pgvector`** (permissive PostgreSQL License) runs as a standard extension inside any self-hosted or managed PostgreSQL instance (`CloudNativePG`, AlloyDB, RDS). It provides exact KNN plus `IVFFlat` and in-memory `HNSW` indexes (`halfvec`/binary quantization supported in modern releases), inheriting PostgreSQL's full relational ecosystem, Row-Level Security (RLS), and `$0` software license floor ([Vector Database Pricing 2026](https://spendark.com/blog/vector-database-pricing/)).

## 2. Mechanics, Protocols & State Models

| Dimension                 | CockroachDB `C-SPANN`                                                              | Google Cloud Spanner `ScaNN`                                                      | PostgreSQL + `pgvector`                                                      |
| :------------------------ | :--------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------- | :--------------------------------------------------------------------------- |
| **Index Structure**       | Disk-backed hierarchical posting lists (`C-SPANN`) + `RaBitQ`                      | Distributed 2- or 3-level quantized tree (`ScaNN`)                                | In-memory `HNSW` graph or `IVFFlat` (single-node / sharded)                  |
| **Tree / Hop Depth**      | 3 levels at 1M vectors; 5 levels at 10B vectors                                    | 2 levels (small/medium) or 3 levels (10B+ scale)                                  | Logarithmic graph hops in RAM (`HNSW`)                                       |
| **Tenant Isolation**      | Native **prefix columns**: `VECTOR INDEX (user_id, embedding)` (and `crdb_region`) | Non-embedding **key columns** + `STORING`/`INCLUDE` leaf-level filtering          | Partitioned tables (`PARTITION BY LIST/HASH`) or filtered HNSW + RLS         |
| **Incremental Writes**    | Real-time incremental inserts/deletes; dynamic splits/merges                       | Fresh reads immediately; docs recommend periodic index rebuilds after bulk growth | Real-time inserts; `HNSW` graph degrades slightly over heavy deletes/updates |
| **Query Tuning**          | `SET vector_search_beam_size = 16`                                                 | Query-time `num_leaves_to_search` option                                          | `hnsw.ef_search` / `ivfflat.probes`                                          |
| **License & Cloud Model** | Source-available / Enterprise; Cockroach Continuum Cloud                           | Proprietary managed GCP service (GCP-credit eligible)                             | **Open Source (PostgreSQL License)**; self-host anywhere                     |

### Prefix-Column Isolation & Sparse-Tenant Recall Mechanics

- **CockroachDB Prefix Columns**: Defining `VECTOR INDEX (tenant_id, embedding)` physically partitions the vector tree per `tenant_id` (and optionally by `crdb_region` for geo-locality) ([Cockroach Labs C-SPANN Blog](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)). Crucially, CockroachDB's planner **only uses the vector index when every prefix column is constrained by equality (`=`) or `IN`**; range predicates like `category_id >= 200` bypass the index entirely ([CockroachDB Vector Indexes Docs](https://docs.cockroachlabs.com/docs/stable/vector-indexes)). For sparse tenants (hundreds to a few thousand vectors), partitioning prevents cross-tenant posting-list pollution and keeps candidate scans small, though `min_partition_size` / `max_partition_size` (e.g., `16`–`128`) and `vector_search_beam_size` must be tuned so tiny partitions do not under-fetch.
- **Spanner Leaf-Level Filtering**: Spanner supports both `STORING`/`INCLUDE` columns (copied into index leaves for leaf-level filtering) and non-embedding **key columns** in `USING scann(doc_embedding, doc_name, author)` for tighter filtering efficiency ([Spanner Vector Indexes Docs](https://docs.cloud.google.com/spanner/docs/vector-indexes)). However, sparse per-tenant filters on a global unpartitioned ScaNN tree can still suffer recall drops if `num_leaves_to_search` is too low relative to tenant selectivity.
- **`pgvector` Filtered Search**: Without per-tenant table partitioning, HNSW post-filtering on a 1% tenant slice causes severe recall collapse unless iterative index scanning is enabled or tenants are isolated into dedicated partitions.

## 3. Benchmarks, Sizing & Cost Floor

| Option                                | License Cost     | Entry / Small-Scale Monthly Floor                                                          | ~10M Vectors (768-dim) Cost Profile                                        | 100M+ Vectors Scaling Behavior                                                        |
| :------------------------------------ | :--------------- | :----------------------------------------------------------------------------------------- | :------------------------------------------------------------------------- | :------------------------------------------------------------------------------------ |
| **Self-Hosted Postgres + `pgvector`** | `$0` (OSS)       | `$0` on existing homelab/VPS (or ~`$50/mo` managed DB)                                     | ~`$120/mo` unquantized RDS; far lower with binary/`halfvec` quantization   | RAM-bound (`$700+/mo` unquantized HNSW) unless quantized or sharded                   |
| **Google Cloud Spanner `ScaNN`**      | Managed GCP      | Scales down to fractional Processing Units; **100% offsettable by GCP credits**            | Billed by compute (PU/nodes) + storage; no separate vector DB cluster      | Disk-backed tree scales cleanly to 10B+ vectors with zero RAM graph blowup            |
| **CockroachDB Continuum (`C-SPANN`)** | Source-available | `$400` 30-day trial; Standard from `$0.057–$0.092/vCPU-hr` (~`$203/mo` at 2 vCPU / 100 GB) | Provisioned vCPU + usage-based storage; CDC add-on `$0.006–$0.023/vCPU-hr` | Near-linear KV range scaling to 10B+ vectors; Mission Critical ~`$1,528/mo` (12 vCPU) |

_Pricing sources_: [Cockroach Labs Pricing (Continuum, Sep 2026)](https://www.cockroachlabs.com/pricing/), [Vector Database Pricing 2026](https://spendark.com/blog/vector-database-pricing/), and [Spanner ANN Blog](https://cloud.google.com/blog/products/databases/spanner-now-supports-approximate-nearest-neighbor-search).

## 4. Failure Modes & Operational Gotchas

1. **Write Blocking During Non-Empty Index Backfill (CockroachDB)**: Creating a `C-SPANN` vector index on a non-empty CockroachDB table requires disabling `sql_safe_updates` and **blocks table writes during backfill** to guarantee index consistency ([CockroachDB Vector Indexes Docs](https://docs.cockroachlabs.com/docs/stable/vector-indexes)). Schema migrations on live `Fleet`/`Super` tables must therefore create the vector index on an empty shadow table or schedule a maintenance window.
2. **Silent Index Bypass on Prefix Mismatch (CockroachDB)**: Any query omitting a leading prefix column or applying an inequality predicate (`>=`, `LIKE`) silently falls off the `C-SPANN` index onto a full scan ([CockroachDB Vector Indexes Docs](https://docs.cockroachlabs.com/docs/stable/vector-indexes)).
3. **Periodic Index Rebuilds After Drift (Spanner)**: Google's Spanner documentation explicitly recommends creating ScaNN indexes _after_ bulk loading embeddings and periodically rebuilding them as new data shifts centroid distributions ([Spanner Vector Indexes Docs](https://docs.cloud.google.com/spanner/docs/vector-indexes)).
4. **Spanner Query-Shape Constraints**: Spanner ANN queries require matching `IS NOT NULL` predicates, matching distance functions (`APPROX_COSINE_DISTANCE`, etc.), a `LIMIT` clause, and the distance expression as the sole `ORDER BY` key ([Spanner ANN Blog](https://cloud.google.com/blog/products/databases/spanner-now-supports-approximate-nearest-neighbor-search)).
5. **RAM Cliff in `pgvector` HNSW**: Leaving 1,536-dim `float32` vectors unquantized in HNSW consumes ~6+ KB/vector plus graph edges in RAM, rapidly outgrowing small Postgres nodes unless `halfvec` or binary quantization is enabled early ([Vector Database Pricing 2026](https://spendark.com/blog/vector-database-pricing/)).

## 5. Cross-Platform, Wasm & Android Implications

All three systems are server-side transactional databases (`pgwire` or GoogleSQL/gRPC) with no direct Wasm or Android embedded runtime:

- **Client Integration**: `id`, `Launchpad`, and Android clients talk to `Fleet`/`Super` APIs (not directly to the vector database), while local-first offline embeddings on desktop/Android/Wasm belong in embedded engines (`LadybugDB`, `SQLite-vec`, or `LanceDB`) synced against the server store.
- **Wire Protocol Portability**: Both CockroachDB (`C-SPANN`) and Spanner (PostgreSQL interface) intentionally mirror `pgvector` SQL idioms (`<->` / `USING scann`), reducing application-layer SQL lock-in if `Fleet` starts on self-hosted PostgreSQL and later promotes high-scale tenants to Spanner.

## 6. Epistemic Boundary: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - CockroachDB `C-SPANN` requires `SET CLUSTER SETTING feature.vector_index.enabled = true`, supports prefix columns with strict `=` / `IN` filtering, blocks writes during backfill on non-empty tables, and uses `min_partition_size`/`max_partition_size` and `vector_search_beam_size` tuning knobs ([CockroachDB Vector Indexes Docs](https://docs.cockroachlabs.com/docs/stable/vector-indexes)).
  - Cockroach Continuum (for orgs created on or after Sep 15, 2026) offers a 30-day `$400` trial, Standard pricing starting at `$0.057–$0.092/vCPU-hr` (~`$203/mo` for 2 vCPU / 100 GB), and Mission Critical from `$0.162/vCPU-hr` (~`$1,528/mo` for 12 vCPU / 100 GB) ([Cockroach Labs Pricing](https://www.cockroachlabs.com/pricing/)).
  - Spanner `ScaNN` supports 2- or 3-level trees, `STORING`/`INCLUDE` and non-embedding key columns for leaf filtering, `APPROX_COSINE_DISTANCE()`/`APPROX_EUCLIDEAN_DISTANCE()`/`APPROX_DOT_PRODUCT()`, and recommends periodic rebuilds after heavy inserts ([Spanner Vector Indexes Docs](https://docs.cloud.google.com/spanner/docs/vector-indexes)).
  - `pgvector` carries a `$0` open-source license cost with instance-only compute/RAM billing ([Vector Database Pricing 2026](https://spendark.com/blog/vector-database-pricing/)).
- **Vendor / Author Claims**:
  - Cockroach Labs' reported 94% index-size reduction via `RaBitQ`, 3-level (1M) / 5-level (10B) depth scaling, and "little to gain from rebuilding the index" are vendor blog claims ([Cockroach Labs C-SPANN Blog](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)).
  - Google Cloud's 10B+ vector scale claim for Spanner ANN and AlloyDB ScaNN's outperformance vs. `pgvector` HNSW are vendor benchmarks ([Spanner ANN Blog](https://cloud.google.com/blog/products/databases/spanner-now-supports-approximate-nearest-neighbor-search); [ScaNN vs pgvector HNSW](https://cloud.google.com/blog/products/databases/how-scann-for-alloydb-vector-search-compares-to-pgvector-hnsw)).
- **Speculation / Open Validation**:
  - Exact `recall@10` on highly skewed multi-tenant `Fleet`/`Super` corpora (e.g., 10,000 tenants with 50–500 chunks each vs. 5 whale tenants with 500k chunks) has not yet been benchmarked head-to-head across `C-SPANN` prefix columns, Spanner `ScaNN` key columns, and `pgvector` iterative scans.

## 7. Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Fleet` & `Super` (Default Self-Hosted & Homelab Tier)**: **Standardize on self-hosted PostgreSQL + `pgvector` (with `halfvec`/binary quantization and RLS/tenant partitioning)** as the `$0`-license baseline. Avoid introducing CockroachDB into self-hosted `Fleet` deployments given its closed-repo shift and source-available licensing friction.
- **`Super` (GCP-Credit Cloud Scale Tier)**: **Use Google Cloud Spanner `ScaNN` (paired with Spanner Graph)** whenever workloads exceed single-node Postgres RAM or require global multi-region consistency, since GCP credits directly absorb Spanner's compute/storage floor and unify SQL + ISO GQL + vector search in one managed service ([Spanner Graph vs. Postgres pgvector](./spanner-graph-vs-postgres-pgvector-for-gcp-credit-workloads.md)).
- **`id`, `Launchpad` & `Roc`**: `id` and `Launchpad` consume RAG retrieval via `Super`/`Fleet` HTTP/gRPC endpoints (keeping local caches embedded); `Roc` arcade runtimes have no direct dependency on distributed SQL vector indexes.

## Primary Citations

1. [Cockroach Labs — Real-Time Indexing for Billions of Vectors with CockroachDB (`C-SPANN`, Jun 23, 2025)](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)
2. [CockroachDB Docs — Vector Indexes (`CREATE VECTOR INDEX`, Prefix Columns & Tuning)](https://docs.cockroachlabs.com/docs/stable/vector-indexes)
3. [Cockroach Labs — Pricing: CockroachDB & Cockroach Continuum](https://www.cockroachlabs.com/pricing/)
4. [Google Cloud Spanner Docs — Create and Manage Vector Indexes (`ScaNN`)](https://docs.cloud.google.com/spanner/docs/vector-indexes)
5. [Google Cloud Blog — Spanner Now Supports Approximate Nearest Neighbor (ANN) Search (Aug 8, 2024)](https://cloud.google.com/blog/products/databases/spanner-now-supports-approximate-nearest-neighbor-search)
6. [Google Cloud Blog — How ScaNN for AlloyDB Vector Search Compares to pgvector HNSW (Mar 11, 2025)](https://cloud.google.com/blog/products/databases/how-scann-for-alloydb-vector-search-compares-to-pgvector-hnsw)
7. [Spendark — Vector Database Pricing 2026: Pinecone, pgvector, Weaviate (Jun 25, 2026)](https://spendark.com/blog/vector-database-pricing/)
