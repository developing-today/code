# AlloyDB AI ScaNN Vector Indexing & Adaptive Filtering vs. Standard `pgvector`

- **Slug**: `alloydb-scann-adaptive-filtering-pgvector`
- **Category**: `software-tools`
- **Lane**: `lane-4 (databases-authz-infra)`
- **Status**: `r2` (Deep Research)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking**: `Refs #20785`
- **Related Items**:
  - [Multi-Model Operational Databases for GraphRAG](../topics-concepts/spanner-graph-alloydb-multimodel-graphrag.md)
  - [GCP AlloyDB Omni 18.4 vs. CloudNativePG & Turso for Fleet](../databases-authz-infra/gcp-alloydb-omni-184-vs-cloudnativepg-and-turso-for-fleet-starter.md)
  - [Turso & libSQL](./turso-libsql.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)

## 1. Architecture & Evolution of Filtered Vector Search in PostgreSQL

Combining Approximate Nearest Neighbor (ANN) vector search with relational `WHERE` filters (multi-tenant `tenant_id`, ACLs, status flags, or recency bounds) is a classic database failure point: naive **post-filtering** fetches `k` nearest neighbors and discards non-matching rows—collapsing recall or returning fewer than `k` rows when predicates are selective—while naive **pre-filtering** skips the vector index entirely and performs an expensive exact scan when predicates match most of the table.

By December 2026, four distinct PostgreSQL/SQLite architectures address filtered vector search:

1. **Google Cloud AlloyDB AI (`ScaNN` + Adaptive Filtering)**: Integrates Google Research's tree-quantized **ScaNN** (`scann_idx`) index with a cost-based **adaptive filtering** optimizer inside PostgreSQL ([AlloyDB AI Adaptive Filtering Docs, Dec 14, 2026](https://docs.cloud.google.com/alloydb/docs/ai/adaptive-filtering)). Inline filtering is supported **exclusively on ScaNN** (not IVF, IVFFlat, or HNSW). At query time, the optimizer dynamically pivots between:
   - **Inline Filtering (Low Selectivity)**: Builds a bitmap from standard B-tree/GIN predicates (`Bitmap Index Scan`) and evaluates only bitmap-matched rows inside the `Custom Scan (vector scan)` on `scann_idx`.
   - **Bitmap-Assisted Pre-Filtering (High Selectivity)**: When a predicate narrows the dataset to a small subset (e.g., `price <= 10` or a small tenant), the optimizer dynamically switches mid-plan to gather matching rows first via Bitmap Index Scan and skip the vector index entirely for exact scoring (switching from pre-filtering back to inline filtering is in Preview as of Dec 2026) ([AlloyDB AI Adaptive Filtering Docs](https://docs.cloud.google.com/alloydb/docs/ai/adaptive-filtering)).
2. **Open-Source `pgvector` (`v0.8.0` → `v0.9.0`, Dec 8, 2026)**: Added **iterative index scans** in `v0.8.0` (`2024-10-30`)—continuing to traverse HNSW or IVFFlat partitions until `LIMIT k` filtered rows are found (bounded by `hnsw.max_scan_tuples`, `ivfflat.max_probes`, or `work_mem`), with `strict_order` (exact distance order) or `relaxed_order` (higher recall, slight reordering) ([pgvector 0.8.0 Release](https://www.postgresql.org/about/news/pgvector-080-released-2952/), [pgEdge Iterative Scans](https://docs.pgedge.com/pgvector/v0-8-1/iterative-index-scans/)). In **`v0.9.0` (Dec 8, 2026)**, `pgvector` **enabled iterative index scans by default for HNSW**, changed default IVFFlat probes to `sqrt(lists)`, added **asynchronous I/O for indexes**, and reduced HNSW vacuum memory usage ([pgvector CHANGELOG](https://github.com/pgvector/pgvector/blob/master/CHANGELOG.md)).
3. **Open-Source `pgvectorscale` (`StreamingDiskANN` + SBQ)**: A Rust (`pgrx`) PostgreSQL extension from Timescale/TigerData that builds on top of `pgvector` (`CREATE EXTENSION vectorscale CASCADE`), adding Microsoft-inspired **StreamingDiskANN** (keeping graph portions on SSD rather than requiring 100% RAM residency), **Statistical Binary Quantization (SBQ)** compression, and **label-based filtered search** applied during graph traversal (note: parallel index builds currently disable label filtering) ([timescale/pgvectorscale GitHub](https://github.com/timescale/pgvectorscale), [Rivestack pgvector vs pgvectorscale, Dec 2026](https://rivestack.io/blog/pgvector-vs-pgvectorscale)).
4. **Turso / libSQL (`DiskANN` over `F32_BLOB`)**: Embedded/edge SQLite-compatible vector search for per-tenant or local-first workloads where a full PostgreSQL cluster is unnecessary.

## 2. Four-Way Comparison & Memory-Threshold Trade-Offs

| Dimension                     | AlloyDB AI `ScaNN` (Cloud / Omni)                                                    | Vanilla `pgvector` (`v0.9.0`, HNSW)                                                                              | `pgvectorscale` (`StreamingDiskANN` + SBQ)                                              | Turso / libSQL (`DiskANN`)                        |
| :---------------------------- | :----------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------- | :------------------------------------------------ |
| **License & Lock-In**         | Proprietary Google Cloud / AlloyDB Omni (`$40/vCPU/mo` prod license)                 | Open source (PostgreSQL License, `$0`)                                                                           | Open source (PostgreSQL License, `$0`)                                                  | Open source (MIT, `$0`)                           |
| **Filtered Search Mechanism** | Cost-based **Adaptive Filtering** (dynamic inline bitmap vs. pre-filter; ScaNN-only) | **Iterative Index Scans** (on by default for HNSW in `v0.9.0`) + partial indexes                                 | **Label-based filtered traversal** + relaxed ordering (materialized CTE for strict)     | SQLite query planner + DiskANN index              |
| **RAM Residency Floor**       | Quantized tree index (lower RAM than full HNSW)                                      | High for full-precision HNSW (`1M × 1536-dim ≈ 6 GB` raw, `~16 GB` RAM with graph; mitigated by `halfvec`/`bit`) | **Disk-resident** (`StreamingDiskANN` + SBQ shines at `10M–50M+` vectors exceeding RAM) | Embedded/local disk-backed                        |
| **Index Types & Vectors**     | ScaNN + `pgvector` types                                                             | `vector` (2k dims), `halfvec` (4k), `bit` (64k), `sparsevec` (1k nnz)                                            | `USING diskann` on `pgvector` `VECTOR` columns (`<=>`, `<->`, `<#>`)                    | `F32_BLOB` / quantized SQLite blobs               |
| **Operational Fit**           | Managed GCP / GCP-credit HTAP & vector benchmarks                                    | Default self-hosted CloudNativePG (`<= 5M–10M` vectors fitting in RAM)                                           | Self-hosted CloudNativePG once vector index exceeds node RAM (`10M–50M+`)               | Per-device `id` / edge `Super` local-first search |

_Sources: [AlloyDB AI Adaptive Filtering](https://docs.cloud.google.com/alloydb/docs/ai/adaptive-filtering), [pgvector CHANGELOG](https://github.com/pgvector/pgvector/blob/master/CHANGELOG.md), [Rivestack](https://rivestack.io/blog/pgvector-vs-pgvectorscale), [timescale/pgvectorscale](https://github.com/timescale/pgvectorscale)._

## 3. Benchmarks, Performance & Failure Modes

- **The RAM Line (`pgvector` vs. `pgvectorscale`)**: `1 million × 1536-dim` `fp32` vectors take `~6 GB` raw and `~16 GB` RAM with an HNSW graph—comfortably hot on a single mid-sized homelab/CloudNativePG node where tuned `pgvector v0.9.0` (with `halfvec` + default iterative scans + async I/O) excels without extra extensions. At `50 million × 768-dim` (`~150 GB` raw before HNSW graph overhead), in-memory HNSW falls off a cliff, and `pgvectorscale`'s disk-backed `StreamingDiskANN` + SBQ maintains sub-100 ms `p99` latency on commodity SSDs ([Rivestack](https://rivestack.io/blog/pgvector-vs-pgvectorscale), [TigerData Blog](https://www.tigerdata.com/blog/why-postgres-wins-for-ai-and-vector-workloads)).
- **Failure Modes**:
  - **AlloyDB Vendor Lock-In & Licensing Cost**: ScaNN and adaptive filtering are proprietary to AlloyDB; self-hosting AlloyDB Omni in production bills `$40/vCPU/month` (including standbys/DR—see [AlloyDB Omni vs. CNPG & Turso](../databases-authz-infra/gcp-alloydb-omni-184-vs-cloudnativepg-and-turso-for-fleet-starter.md)), making it uneconomical for homelab production outside free evaluation or GCP credits.
  - **`pgvector` Iterative Scan Tail Latency**: On ultra-selective predicates (`< 0.1%` of rows) without a matching partial index or B-tree pre-filter, `pgvector` iterative scans may walk up to `hnsw.max_scan_tuples` before terminating—always pair multi-tenant `tenant_id` filters with partitioning or partial indexes for large tenants.
  - **`pgvectorscale` Parallel Build Limitation**: Label-based filtering in `pgvectorscale` does not yet support parallel index builds (`timescale/pgvectorscale`), and relaxed ordering requires a materialized CTE when strict distance sorting is mandatory.

## 4. Cross-Platform, Wasm & Android Implications

- **Client/Edge (`id` & Android/Wasm)**: PostgreSQL vector extensions (`ScaNN`, `pgvector`, `pgvectorscale`) are server-side only; for offline semantic search inside `id` on Android/desktop or browser Wasm, pair server-side Postgres with **Turso/libSQL** embedded vector tables or compact client-side quantized indexes synced over `iroh-blobs`.

## 5. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: AlloyDB AI adaptive filtering supports inline filtering **only** with ScaNN (not IVF/IVFFlat/HNSW) and dynamically switches between inline bitmap-assisted vector scans and pre-filtering, with pre-filter-to-inline in Preview (`docs.cloud.google.com/alloydb/docs/ai/adaptive-filtering`, Dec 14, 2026); `pgvector 0.8.0` (Oct 30, 2024) added iterative index scans (`strict_order`/`relaxed_order`) and `pgvector 0.9.0` (Dec 8, 2026) enabled HNSW iterative scans by default plus async I/O (`github.com/pgvector/pgvector/blob/master/CHANGELOG.md`); `pgvectorscale` provides `StreamingDiskANN`, SBQ, and label-based filtering (`github.com/timescale/pgvectorscale`).
- **Vendor Claims**: Timescale/TigerData's `28×` lower `p95` latency and `16×` higher throughput vs. Pinecone `s1` on 50M Cohere 768-dim embeddings at 99% recall are vendor-published benchmark results (`dbvis.com`, `tigerdata.com`).
- **Speculation / Open Engineering Work**: Head-to-head filtered-recall benchmarks on `Super`'s actual multi-tenant ACL query distribution (`pgvector 0.9.0` iterative scans vs. `pgvectorscale` labels vs. AlloyDB ScaNN under GCP credits) remain to be run.

## 6. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`Fleet` & `Super` Production Default**: Run open-source **CloudNativePG + `pgvector 0.9.0+`** (with default HNSW iterative scans, `halfvec` quantization, and tenant partitioning/partial indexes) for `$0` licensing and zero vendor lock-in. Add **`pgvectorscale` (`StreamingDiskANN`)** additively only if a `Super` corpus outgrows node RAM (`> 5–10M` embeddings).
- **AlloyDB AI ScaNN Evaluation**: Use free AlloyDB Omni evaluation or GCP credits strictly as a benchmark reference for complex multi-predicate GraphRAG / adaptive-filtering workloads rather than adopting proprietary ScaNN as a hard production dependency.
- **`id`, `Launchpad` & `Roc`**: Keep per-user/local-first embeddings in **Turso/libSQL** (`F32_BLOB`) so offline search works on Android/desktop without requiring a live Postgres connection.

## 7. Primary Citations

- [Google Cloud Docs — Understand Adaptive Filtering in AlloyDB AI (Updated Dec 14, 2026)](https://docs.cloud.google.com/alloydb/docs/ai/adaptive-filtering)
- [pgvector — `CHANGELOG.md` (`v0.8.0` & `v0.9.0` Dec 8, 2026)](https://github.com/pgvector/pgvector/blob/master/CHANGELOG.md)
- [PostgreSQL News — `pgvector 0.8.0` Released (Iterative Index Scans)](https://www.postgresql.org/about/news/pgvector-080-released-2952/)
- [pgEdge Docs — `pgvector` Iterative Index Scans (`strict_order` vs. `relaxed_order`)](https://docs.pgedge.com/pgvector/v0-8-1/iterative-index-scans/)
- [timescale/pgvectorscale — `StreamingDiskANN`, SBQ & Label Filtering (GitHub)](https://github.com/timescale/pgvectorscale)
- [Rivestack — `pgvector` vs. `pgvectorscale`: The RAM Line That Decides It (Updated Dec 23, 2026)](https://rivestack.io/blog/pgvector-vs-pgvectorscale)
- [Google Cloud Developer Forums — Architect's Guide to GraphRAG (AlloyDB AI & ScaNN, Sep 2026)](https://discuss.google.dev/t/architect-s-guide-to-graphrag-from-decoupled-stacks-to-multi-model-engines/398228)
