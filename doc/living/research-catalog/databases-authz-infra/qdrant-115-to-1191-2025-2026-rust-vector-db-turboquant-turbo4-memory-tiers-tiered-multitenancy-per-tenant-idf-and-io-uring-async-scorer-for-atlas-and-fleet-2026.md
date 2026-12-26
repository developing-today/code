# Qdrant (`1.15`–`1.19.1+`, 2025–Nov 2026): Apache-2.0 Rust Vector DB, `TurboQuant` / `Turbo4` (9× Compression), Unified Memory Tiers (`pinned`/`cached`/`cold`), Tiered Multitenancy, Per-Tenant IDF & `io_uring` `async_scorer` for `Atlas` and `Fleet`

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Batch**: `research-library-lane4-b100-v1`
- **Researched**: 2026-12-26
- **Scope**: Distributed Rust vector & hybrid-search database (`Apache-2.0`), quantization (`TurboQuant`, `Turbo4`, asymmetric binary/scalar), disk-first HNSW (`inline_storage`, `io_uring` `async_scorer`), multi-tenant sharding & per-tenant IDF, and comparison vs. `pgvector`, ClickHouse `QBit`, CockroachDB `CSPANN`, and Spanner Graph for `Atlas` and `Fleet`
- **Tracking**: `Refs #20785`

## Executive Summary

Between late 2025 and November 2026, **Qdrant (`v1.15` → `v1.19.1+`)**—an **Apache-2.0** distributed vector and hybrid-search engine written in Rust—solved the three operational bottlenecks that historically made dedicated vector databases expensive to self-host on bare-metal Kubernetes (`Fleet` / Talos Linux) and multi-tenant platforms (`Atlas`):

1. **RAM & disk footprint collapse (`TurboQuant` in `1.18`, `Turbo4` datatype in `1.19`, `inline_storage` in `1.16`)**: `TurboQuant` (based on Google Research's fast Hadamard rotation, extended with RaBitQ-style length renormalization, per-coordinate calibration, and SIMD kernels) delivers 4-bit quantization across Cosine, Dot, and L2; **`Turbo4` (`1.19`)** drops the full-precision copy entirely (36 bits → 4 bits per coordinate = **9× storage reduction**, especially impactful for ColBERT multi-vectors), while **`inline_storage` (`1.16`)** packs quantized vectors inside HNSW graph nodes to cut random disk reads per HNSW hop from ~32 pages down to ~2 4 KB pages.
2. **Unified Memory Tiers (`1.19`) & `io_uring` `async_scorer`**: Replaces fragmented `on_disk` / `always_ram` / `on_disk_payload` knobs with one consistent `memory` parameter (`pinned`, `cached`, `cold`) per component (vectors, HNSW links, quantized vectors, sparse index, payloads, payload indexes). Paired with Linux **`io_uring` `async_scorer`** and two-stage prefetch-and-rescore, Qdrant runs large corpora off NVMe without blowing out RAM.
3. **Production multi-tenancy & operational hygiene (`1.16`–`1.19.1` & Nov 2026)**: **Tiered Multitenancy** (`1.16`) combines shared fallback shards with live, zero-downtime **Tenant Promotion** to dedicated shards; **Per-Tenant IDF Statistics** (`1.19`) fix cross-tenant BM25/sparse vocabulary distortion; **live add/remove named vectors** (`1.18`) enable zero-recreation embedding model migrations; and **Nov 2026** adds S3/R2-compatible snapshots, BM25 on full-text indexes, and a **code tokenizer** directly useful for `Atlas` code search.

---

## Release Evolution (`v1.15` through `v1.19.1` & Nov 2026)

| Release       | Date         | Key Capabilities & Operational Changes                                                                                                                                                                                                                                                                                                                                                                                                                                |
| ------------- | ------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`v1.15.0`** | 2025         | 1.5-bit & 2-bit binary quantization (16× compression with stronger recall on `<1,000`-dim embeddings than 1-bit); **Asymmetric Quantization** (e.g., binary stored vectors + scalar-quantized queries).                                                                                                                                                                                                                                                               |
| **`v1.16.0`** | Nov 19, 2025 | **Tiered Multitenancy** (user-defined shards + fallback shards + live zero-downtime Tenant Promotion); **ACORN** filtered vector search; **Inline Storage** (`inline_storage: true` inside HNSW nodes); conditional updates; `text_any` + ASCII folding full-text search.                                                                                                                                                                                             |
| **`v1.17.0`** | Feb 20, 2026 | **Relevance Feedback Query** (positive/negative context pairs); **delayed fan-outs** (hedged replica reads to cut tail latency); write-load unoptimized-segment throttling; `/cluster/telemetry` (leader elections, resharding, shard transfers); selective payload-index HNSW reflection; **audit logging**; separate metrics port for Kubernetes `NetworkPolicy` isolation & `VolumeAttributesClasses`.                                                             |
| **`v1.18.0`** | May 11, 2026 | **TurboQuant** (Google Research fast Hadamard rotation + RaBitQ-inspired length renormalization + per-coordinate calibration + SIMD for Cosine/Dot/L2); **live add/remove named vectors** (zero-downtime embedding migrations); cluster-wide collection memory monitoring; queryable audit logs + `traceparent`/`x-request-id` correlation; `/metrics?per_collection=true`; strict-mode guardrails; WAL vector-dimension pre-validation and pre-upload snapshot auth. |
| **`v1.19.0`** | Aug 5, 2026  | **`Turbo4` datatype** (single-copy 4-bit storage = **9× storage reduction**, no full-precision rescore copy); **Unified Memory Tiers (`pinned`, `cached`, `cold`)** across all collection components (including pinnable HNSW links & cached sparse indexes); **Per-Tenant IDF Statistics** for multi-tenant sparse/BM25 search; prefix match & slice filters.                                                                                                        |
| **`v1.19.1`** | Sep 4, 2026  | Reworked 4-bit TurboQuant SIMD + prefetching; **1.5× faster shard transfers** for payload-heavy collections; fixed payload-index build consistency bug.                                                                                                                                                                                                                                                                                                               |
| **Nov 2026**  | Nov 2026     | **S3 / S3-compatible snapshot storage** (Cloudflare R2 / Garage); **BM25 scoring on full-text indexes**; **code tokenizer** for code search; per-element nested filters; `turbo16` & `turbo8` datatypes; memory tiers extended to ID tracker.                                                                                                                                                                                                                         |

_Sources: [Qdrant 1.16 Blog (Nov 19, 2025)](https://qdrant.tech/blog/qdrant-1.16.x/), [Qdrant 1.17 Blog (Feb 20, 2026)](https://qdrant.tech/blog/qdrant-1.17.x/), [Qdrant 1.18 Blog (May 11, 2026)](https://qdrant.tech/blog/qdrant-1.18.x/), [Qdrant 1.19 Blog (Aug 5, 2026)](https://qdrant.tech/blog/qdrant-1.19.x/), [Qdrant Changelog](https://qdrant.tech/changelog/), [Qdrant Quantization Docs](https://qdrant.tech/documentation/manage-data/quantization/)._

---

## Architecture Deep Dive: Quantization, Memory Tiers & Multi-Tenant Sharding

### 1. Quantization Spectrum: Recall vs. Storage Economics

| Method                                      | Compression                        | Rescoring Support                                             | Best Fit for `Atlas` & `Fleet`                                                       |
| ------------------------------------------- | ---------------------------------- | ------------------------------------------------------------- | ------------------------------------------------------------------------------------ |
| **Scalar (`INT8`)**                         | 4× (`<1%` typical error)           | Yes (on-disk originals)                                       | Safe baseline when RAM is plentiful                                                  |
| **Binary (`1-bit` / `1.5-bit` / `2-bit`)**  | 32× / ~21× / 16×                   | Yes (pair with Asymmetric scalar queries)                     | High-dim embeddings (`>=1024d`) on tight RAM                                         |
| **`TurboQuant` (`1.18`, 2-bit / 4-bit)**    | 16× / 8× (RAM)                     | **Yes** (two-copy: originals `cold` on NVMe + `async_scorer`) | **Default starting point** for Cosine/Dot/L2 when high recall (`~0.96+`) is required |
| **`Turbo4` Datatype (`1.19`, single-copy)** | **9× total disk** (36b → 4b/coord) | **No** (originals discarded)                                  | Massive ColBERT multi-vector or cost-capped disk corpora where disk I/O dominates    |

### 2. Unified Memory Tiers (`1.19`) & Disk-First HNSW

In `1.19+`, every collection component accepts a single `memory` tier:

- **`pinned`**: Loaded fully into RAM and never evicted (ideal for quantized vectors and hot HNSW graph links).
- **`cached`**: Stored on disk with OS page-cache pre-warming at startup, evictable under memory pressure.
- **`cold`**: Lazily read from NVMe on demand (ideal for original `float32` vectors during bounded two-stage rescoring).

Combining **`inline_storage: true`** (embedding quantized vectors directly inside HNSW nodes) with **`io_uring` `async_scorer=true`** collapses random disk reads per HNSW traversal step from `1 + M0` (~32 random reads for `M=16, M0=32`) down to ~2 4 KB pages while parallelizing rescore reads asynchronously.

### 3. Tiered Multitenancy & Per-Tenant IDF (`1.16` + `1.19`)

Historically, multi-tenant vector DBs forced an ugly binary choice: one collection per tenant (metadata/memory explosion) or one shared collection (noisy neighbors + corrupted global BM25 IDF statistics). Qdrant `1.16`–`1.19` resolves both:

- Small tenants share a **fallback shard** routed transparently by shard key.
- Growing tenants are **promoted live** to dedicated shards via internal shard transfer without downtime or application routing changes.
- **Per-Tenant IDF (`1.19`)** scopes sparse/BM25 inverse document frequency to a single tenant's corpus so Tenant A's vocabulary never skews Tenant B's ranking.

---

## Benchmarks, Scale Proof Points & Operational Guardrails

- **Vendor Benchmark vs. Elasticsearch DiskBBQ (`1.18.2`, Jul 8, 2026 — vendor-published)**: On `wiki_dpr_e5` (21M × 768d, HNSW `m=16`, `ef_construct=256`, concurrency 4, ~0.96 recall), Qdrant `1.18.2` using **TurboQuant 4-bit + `vectors.on_disk=true` + `io_uring` `async_scorer=true` + two-stage prefetch-and-rescore** reported **67.2 QPS / 59.5 ms avg latency** on `3 × (2 vCPU / 8 GiB RAM)` and **111.9 QPS / 35.7 ms** on `3 × (4 vCPU / 16 GiB RAM)`, compared against Elastic's published Enterprise `bbq_disk` figure of **32.4 QPS / 122.6 ms** on `7 vCPU / 26 GiB` ([Qdrant Benchmark Blog, Jul 8, 2026](https://qdrant.tech/blog/benchmark-elastic-diskbbq/)). _Note: This is a Qdrant-authored benchmark; reproduce on `Atlas` workloads before sizing production clusters._
- **Production Single-Node Scale Case Study (Poliscope, Oct 15, 2026)**: Runs OSS Qdrant `1.19` on a single 256 GB RAM bare-metal Hetzner node holding **130 million points** (1,536-dim dense + built-in BM25 sparse with IDF modifier) across 12 shards alongside its API ([Poliscope Case Study](https://qdrant.tech/blog/case-study-poliscope/)).
- **Operational Failure Modes & Upgrade Invariants**:
  - **No skip-level upgrades**: Self-hosted clusters must step sequentially through the latest patch of each intermediate minor release (`1.16.x → 1.17.x → 1.18.x → 1.19.x`).
  - **Write-amplification / unoptimized segments**: Heavy ingestion can outpace HNSW indexing; enable `1.17` unoptimized-segment throttling and monitor `/cluster/telemetry` + `/metrics?per_collection=true`.
  - **Manhattan (L1) distance caveat**: Qdrant notes TurboQuant targets Cosine, Dot, and L2; for L1 distance, use Scalar or Binary quantization instead ([Qdrant Quantization Docs](https://qdrant.tech/documentation/manage-data/quantization/)).

---

## Positioning vs. Existing `developing-today/code` Vector Options

| Engine                          | License               | Best Role in `developing-today/code`                                                                                                                                               |
| ------------------------------- | --------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Qdrant `1.19.1+`**            | **Apache-2.0** (Rust) | Dedicated high-scale hybrid (dense + BM25/code-tokenizer sparse + ColBERT) & multi-tenant vector retrieval for **`Atlas`** on **`Fleet`/Talos** with NVMe/LINSTOR and R2 snapshots |
| **CloudNativePG + `pgvector`**  | PostgreSQL / OSS      | Transactional relational + small-to-medium vector workloads where single-DB ACID joins beat operating a second datastore                                                           |
| **ClickHouse `26.12` (`QBit`)** | Apache-2.0 (OSS core) | Analytical/telemetry OLAP + vector filtering over massive append-only event tables                                                                                                 |
| **Google Cloud Spanner Graph**  | Managed GCP           | Global multi-shard graph + vector/full-text when already standardized on Spanner Enterprise                                                                                        |

---

## Concrete Recommendations for `developing-today/code` (`Atlas` & `Fleet`)

1. **Adopt Qdrant `1.19.1+` (with Nov 2026 Code Tokenizer & S3 Snapshots) for `Atlas` Semantic/Code Search**: Pair dense embeddings (`TurboQuant` 4-bit `pinned` + original vectors `cold` on NVMe with `io_uring` `async_scorer=true`) with Qdrant's built-in **BM25 + code tokenizer** and **Per-Tenant IDF** for hybrid code/doc retrieval.
2. **Back Snapshots with Cloudflare R2 or Garage S3**: Use the Nov 2026 S3-compatible snapshot backend rather than extra snapshot PVCs on Talos/LINSTOR, keeping local NVMe dedicated to hot HNSW/WAL segments.
3. **Use Live Named-Vector Migrations (`1.18`) for Embedding Upgrades**: Never rebuild `Atlas` collections from scratch when swapping embedding models—add a new named vector, backfill asynchronously, cut over queries, and drop the old vector field.
4. **Enforce Strict Mode, Separate Metrics Port & Audit Log Tracing**: Run Qdrant on Talos Kubernetes with `strict_mode` guardrails enabled, the `1.17` separate metrics port locked down via Cilium `NetworkPolicy`, and `traceparent` propagation into Qdrant's `1.18` queryable audit logs.

---

## Related Research Catalog Documents

- [CloudNativePG `1.30` with `pgvector` and LINSTOR on Talos Homelab](./cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md)
- [ClickHouse `25.8`–`26.12` (2025–2026): Iceberg, Vortex, `QBit` Vectors, Adaptive Codecs & SharedMergeTree FOSS Boundary for `Fleet` and `Atlas`](./clickhouse-258-to-2612-2025-2026-iceberg-vortex-qbit-vectors-adaptive-codecs-and-sharedmergetree-foss-boundary-for-fleet-and-atlas-2026.md)
- [Spanner Graph Vector KNN/ANN & `QUERYDATA` GQL (2026 Refresh)](./spanner-graph-vector-knn-ann-and-querydata-gql-2026-refresh.md)
- [SlateDB `0.12`–`0.18.1` (2026): Object-Storage LSM Tree, Writer Fencing, Distributed Compaction & R2 Economics for `Fleet` and `id`](./slatedb-012-to-0181-2026-object-storage-lsm-tree-writer-fencing-distributed-compaction-mirror-and-r2-economics-for-fleet-and-id-2026.md)
- [LINSTOR `1.36.0`: CBT Incremental DRBD Backups, Snapshot Cloning, H2 Durability & `drbd-utils 9.36.2` (2026)](./linstor-1360-cbt-incremental-drbd-backups-snapshot-cloning-h2-durability-and-drbd-utils-9362-2026.md)
- [CockroachDB `25.2`/`25.4` LTS & `26.1`: `CSPANN` Distributed Vector Index, Go `1.25`, FIPS 140-3 & Multi-Family Isolation Fixes (2026)](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)

---

## Primary Sources

- [Qdrant `1.19` — `TurboQuant` Datatype (`Turbo4`), Memory Tiers & Per-Tenant IDF (Aug 5, 2026)](https://qdrant.tech/blog/qdrant-1.19.x/)
- [Qdrant `1.18` — `TurboQuant`, Live Named Vectors, Memory Monitoring & Audit Log Query API (May 11, 2026)](https://qdrant.tech/blog/qdrant-1.18.x/)
- [Qdrant `1.17` — Relevance Feedback, Delayed Fan-Outs, Cluster Telemetry & Audit Logging (Feb 20, 2026)](https://qdrant.tech/blog/qdrant-1.17.x/)
- [Qdrant `1.16` — Tiered Multitenancy, ACORN & Inline HNSW Storage (Nov 19, 2025)](https://qdrant.tech/blog/qdrant-1.16.x/)
- [Qdrant Changelog (`v1.19.1` Sep 4, 2026 & Nov 2026 S3 Snapshots / Code Tokenizer / BM25)](https://qdrant.tech/changelog/)
- [Qdrant Benchmark — Qdrant `1.18.2` (`TurboQuant` + `io_uring` `async_scorer`) vs. Elastic DiskBBQ (Jul 8, 2026)](https://qdrant.tech/blog/benchmark-elastic-diskbbq/)
- [Qdrant Case Study — Poliscope 130M Points on Single-Node OSS Qdrant `1.19` (Oct 15, 2026)](https://qdrant.tech/blog/case-study-poliscope/)
- [Qdrant Official Quantization Documentation](https://qdrant.tech/documentation/manage-data/quantization/)
- [Qdrant Essentials Course — Vector Quantization & Dual Storage Architecture](https://qdrant.tech/course/essentials/day-4/what-is-quantization/)
