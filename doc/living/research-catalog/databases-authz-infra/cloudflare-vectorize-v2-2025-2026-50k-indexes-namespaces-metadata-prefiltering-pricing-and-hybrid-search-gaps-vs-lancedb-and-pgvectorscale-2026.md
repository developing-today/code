# Cloudflare Vectorize v2 (2025–2026): 20M-Vector Indexes, 50k Multi-Tenant Namespaces, Metadata Pre-Filtering, Dimension Pricing, and Hybrid-Search Gaps

- **Category**: Databases, AuthZ & Infra — Managed Serverless Vector Search & Cloudflare Data Platform
- **Last Verified**: 2026-12-27
- **Primary Upstream**: [Cloudflare Vectorize Limits (Oct 30, 2026)](https://developers.cloudflare.com/vectorize/platform/limits/), [Pricing (Dec 8, 2026)](https://developers.cloudflare.com/vectorize/platform/pricing/), [Metadata Filtering (Dec 8, 2026)](https://developers.cloudflare.com/vectorize/reference/metadata-filtering/), [Changelog (Apr 21, 2026)](https://developers.cloudflare.com/vectorize/platform/changelog/)
- **Related Program**: Research Library (`#20785`), `atlas`, `launchpad`, `id`, `fleet`
- **Companion Catalog Entries**:
  - [Cloudflare Durable Objects SQLite and R2 Iceberg](./cloudflare-durable-objects-sqlite-and-r2-iceberg-2026.md)
  - [Cloudflare Basin Pipelines GA, Iceberg Sinks, and `cf-cli`](./cloudflare-basin-pipelines-ga-iceberg-sinks-and-cf-cli-cloudflare-config-ts-2026.md)
  - [LanceDB and Lance 2.3 (2025–2026): Planar Layout, Bitpacking, and R2/GCS Lakehouse vs. Qdrant, SlateDB, and DuckLake](./lancedb-and-lance-23-2025-2026-planar-layout-bitpacking-lancedb-c-namespace-and-r2-gcs-lakehouse-vs-qdrant-slatedb-and-ducklake-2026.md)
  - [PostgreSQL Analytics, Search & Vector Extensions (2025–2026): `pg_duckdb`, `ParadeDB`, `pg_textsearch`, and `pgvectorscale`](./postgresql-analytics-search-vector-extensions-2025-2026-pg-duckdb-111-paradedb-0281-pg-textsearch-161-and-pgvectorscale-for-fleet-and-talos-2026.md)
  - [Spanner Graph Vector kNN/ANN and `QUERYDATA` GQL (2026 Refresh)](./spanner-graph-vector-knn-ann-and-querydata-gql-2026-refresh.md)
  - [CockroachDB 25.2–26.1: C-SPANN Distributed Vector Index](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)

## Executive Summary

**Cloudflare Vectorize (v2 GA)** is Cloudflare's globally distributed, serverless dense-vector database designed to pair natively with Workers, Workers AI, D1, and R2. While V1 indexes (now deprecated) were capped at 200,000 vectors per index and 100 indexes per account, Vectorize v2 scales to **20,000,000 vectors per index**, **50,000 indexes per account**, and **50,000 namespaces per index** on the Workers Paid plan ([Limits](https://developers.cloudflare.com/vectorize/platform/limits/)).

For `developing-today/code` (`launchpad`, `atlas`, and Cloudflare-hosted `id` services), Vectorize v2 is attractive for zero-ops, per-tenant semantic search at low-to-moderate query volume (e.g., an example 50k-vector, 768-dim, 200k-query/month production workload prices at **$1.94/month** under Cloudflare's published formula). However, three verified architectural limits constrain where it fits: (1) a **1,536-dimension (`float32`) ceiling**, (2) **up-front metadata index creation** (indexes must exist before vectors are inserted, capped at 10 metadata indexes per Vectorize index and 64 bytes per indexed field), and (3) **no documented native BM25/sparse hybrid search**, requiring either D1 FTS5/ParadeDB fusion or LanceDB/pgvectorscale when lexical + dense retrieval is mandatory.

## Verified Platform Limits (Oct 30, 2026)

| Feature                           | Workers Free                               | Workers Paid                               | Notes / Constraints                                                                                                           |
| :-------------------------------- | :----------------------------------------- | :----------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------- |
| **Indexes per account**           | 100                                        | Unlimited (50,000 default)                 | First 50,000 included; `$0.10/month` per additional index (empty indexes still count).                                        |
| **Vectors per index**             | 20,000,000                                 | 20,000,000                                 | Legacy V1 indexes (deprecated) capped at 200,000.                                                                             |
| **Namespaces per index**          | 1,000                                      | 50,000                                     | Max 64-byte namespace name; each vector belongs to at most one namespace.                                                     |
| **Vector dimensions & precision** | 1,536 (`float32`)                          | 1,536 (`float32`)                          | Excludes 3,072-dim embeddings unless truncated via Matryoshka/PCA.                                                            |
| **Distance metrics**              | `cosine`, `euclidean` (L2), `dot-product`  | `cosine`, `euclidean` (L2), `dot-product`  | `dot-product` uses negative dot product ([Summary](https://www.developersdigest.tech/vector-databases/cloudflare-vectorize)). |
| **Metadata per vector**           | 10 KiB                                     | 10 KiB                                     | Max 10 metadata indexes per Vectorize index; 64 bytes indexed data per field per vector.                                      |
| **Max `topK` results**            | 50 (with values/metadata) / 100 (IDs only) | 50 (with values/metadata) / 100 (IDs only) | Up from 20 in V1.                                                                                                             |
| **Upsert batch / upload**         | 1,000 (Workers) / 5,000 (HTTP API)         | 1,000 (Workers) / 5,000 (HTTP API)         | Max 100 MB upload payload; `list-vectors` returns up to 1,000 per page.                                                       |

Source: [Cloudflare Vectorize Limits](https://developers.cloudflare.com/vectorize/platform/limits/) (updated Oct 30, 2026) and [Metadata Filtering](https://developers.cloudflare.com/vectorize/reference/metadata-filtering/) (updated Dec 8, 2026).

## Architecture, Filtering Semantics, and Operational Gotchas

### 1. Multi-Tenancy: Namespaces vs. Dedicated Indexes

Vectorize v2 supports two isolation patterns on Workers Paid:

- **Namespace-per-tenant (up to 50,000 namespaces/index)**: Namespace filtering is applied _before_ metadata filters and top-K ranking, isolating tenant queries inside a shared index ([Metadata Filtering](https://developers.cloudflare.com/vectorize/reference/metadata-filtering/)). A vector can belong to only one namespace.
- **Index-per-tenant (up to 50,000 indexes/account included)**: Useful when tenants require distinct embedding dimensions, distance metrics, or independent lifecycle deletion. Note that empty indexes still consume the 50,000-index allocation ([Pricing](https://developers.cloudflare.com/vectorize/platform/pricing/)).

### 2. Pre-Filtering & Schema-First Metadata Constraints

Metadata filtering in Vectorize applies **pre-filtering** (matching vectors are filtered first, then `topK` is selected from the filtered set) across `string`, `number` (`float64` precision), and `boolean` properties ([Metadata Filtering](https://developers.cloudflare.com/vectorize/reference/metadata-filtering/)). Operational gotchas:

- **Must declare before ingest**: Metadata indexes must be created _before_ vectors are inserted; retroactively adding a metadata index does not backfill existing vectors.
- **64-byte indexed value cap & 10-index cap**: Long URLs, file paths, or multi-tag arrays cannot be indexed verbatim inside a 64-byte metadata index slot—hash or normalize keys before upsert.
- **Opaque underlying ANN algorithm**: Cloudflare's official limits, pricing, and create-index docs do not disclose the specific ANN index algorithm or expose recall/efSearch tuning knobs ([Independent Audit, Oct 18, 2026](https://www.developersdigest.tech/vector-databases/cloudflare-vectorize)).

### 3. Dimension-Based Pricing Mechanics (Dec 8, 2026)

Vectorize bills on two dimension-scaled meters ([Pricing](https://developers.cloudflare.com/vectorize/platform/pricing/)):

- **Queried Vector Dimensions**: Workers Free includes **30M/month**; Workers Paid includes **50M/month**, then **`$0.01` per 1M** queried dimensions. Crucially, Cloudflare's billing formula is `((queries + stored_vectors) * dimensions)` for the worked examples—meaning index size scales into the queried-dimension calculation alongside query count.
- **Stored Vector Dimensions**: Workers Free includes **5M**; Workers Paid includes **10M**, then **`$0.05` per 100M** stored dimensions.

Published Cloudflare cost examples (Workers Paid):

- **Small (5,000 vectors, 384 dims, 10,000 queries/mo)**: `$0.06/mo` (covered by included tier).
- **Production (50,000 vectors, 768 dims, 200,000 queries/mo)**: `$1.94/mo`.
- **Large (250,000 vectors, 768 dims, 500,000 queries/mo)**: `$5.86/mo`.
- **XL (500,000 vectors, 1,536 dims, 1,000,000 queries/mo)**: `$23.42/mo`.

## Vector Store Comparison for `developing-today/code`

| Dimension                        | Cloudflare Vectorize v2                                       | LanceDB / Lance `2.3` on R2                                           | PostgreSQL + `pgvectorscale` + `ParadeDB`                             | Spanner Graph Vector Search                |
| :------------------------------- | :------------------------------------------------------------ | :-------------------------------------------------------------------- | :-------------------------------------------------------------------- | :----------------------------------------- |
| **Deployment Model**             | Serverless edge binding (Workers)                             | Embedded / object-storage lakehouse (R2/GCS)                          | Self-hosted on Talos/CNPG + LINSTOR                                   | Managed GCP multi-region                   |
| **Max Dimensions**               | 1,536 (`float32`)                                             | Arbitrary (plus quantization/bitpacking)                              | Arbitrary (DiskANN / StreamingDiskANN)                                | High-dim ANN + exact kNN                   |
| **Native Hybrid (BM25 + Dense)** | Not documented (dense-only)                                   | Yes (full-text + vector in Lance)                                     | Yes (`ParadeDB`/`pg_textsearch` + `pgvectorscale`)                    | Yes (SQL/GQL full-text + vector)           |
| **Multi-Tenancy Ceiling**        | 50k indexes × 50k namespaces                                  | Per-prefix / per-table on R2                                          | Per-schema / RLS / tenant key                                         | Per-tenant key prefix / interleaved        |
| **Best Fit in This Repo**        | Edge RAG & lightweight semantic lookup in `launchpad` Workers | Offline/local + R2-backed `atlas` code/doc corpora with hybrid search | Transactional + hybrid search in self-hosted `fleet` / Talos Postgres | Global graph + vector joins in GCP `atlas` |

## Actionable Recommendations for `developing-today/code`

1. **Use Vectorize v2 for Edge-Native `launchpad` Semantic Lookup**: Pair Workers + Vectorize v2 with 768-dim or Matryoshka-truncated 1,536-dim embeddings and namespace-per-tenant isolation when low-ops edge latency and `$0`–`$5/mo` economics matter more than custom ANN tuning.
2. **Enforce Schema-First Metadata Migrations**: Wrap Vectorize index creation in declarative IaC/Wrangler scripts that create all required metadata indexes (≤10 fields, ≤64-byte normalized keys) _before_ any ingestion worker runs.
3. **Pair with D1 FTS5 or Use LanceDB/Postgres for Code Search (`atlas`)**: Because Vectorize does not document native BM25/sparse hybrid search and caps dimensions at 1,536, do not use it alone for identifier-heavy code retrieval in `atlas`; fuse it with D1 FTS5 via Reciprocal Rank Fusion (RRF) on Workers, or use LanceDB on R2 / `pgvectorscale` + `ParadeDB` on Talos.

## Primary Sources

- [Cloudflare Vectorize Limits (Oct 30, 2026)](https://developers.cloudflare.com/vectorize/platform/limits/) — 20M vectors/index, 50k indexes/account, 50k namespaces/index, 1,536-dim `float32` ceiling, `topK` 50/100, 10 metadata indexes/index, V1 deprecation.
- [Cloudflare Vectorize Pricing (Dec 8, 2026)](https://developers.cloudflare.com/vectorize/platform/pricing/) — Free vs. Workers Paid allocations, queried/stored dimension meters, `$0.10/index` over 50k, worked monthly cost examples.
- [Cloudflare Vectorize Metadata Filtering (Dec 8, 2026)](https://developers.cloudflare.com/vectorize/reference/metadata-filtering/) — Pre-filtering execution order (namespace before metadata), `string`/`number` (`float64`)/`boolean` types, must-create-before-insert requirement.
- [Cloudflare Vectorize Changelog (Apr 21, 2026)](https://developers.cloudflare.com/vectorize/platform/changelog/) — V2 GA timeline and 50,000 index/namespace limit increases.
- [Cloudflare Vectorize Feature & Pricing Verification (Oct 18, 2026)](https://www.developersdigest.tech/vector-databases/cloudflare-vectorize) — Independent verification of distance metrics, undocumented ANN algorithm, and absence of documented native hybrid/sparse search.
