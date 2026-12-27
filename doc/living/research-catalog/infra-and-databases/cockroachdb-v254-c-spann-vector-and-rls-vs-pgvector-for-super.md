---
slug: cockroachdb-v254-c-spann-vector-and-rls-vs-pgvector-for-super
title: "Comparing CockroachDB v25.4 LTS (C-SPANN Vector + RLS) vs. CloudNativePG + pgvector for Super"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-26"
next_refresh_at: "2027-03-26"
related_items:
  - cockroachdb-v252-to-v254-lts-and-v261-2025-2026-c-spann-rabitq-vector-indexing-rls-and-buffered-writes-2026.md
  - google-cloud-spanner-graph-iso-gql-2025-to-nov-2026-path-patterns-graphrag-and-querydata-nl-to-gql-2026.md
---

# Comparing `CockroachDB v25.4` LTS (`C-SPANN` Vector + RLS) vs. `CloudNativePG` + `pgvector` for `Super`

- **Slug**: `cockroachdb-v254-c-spann-vector-and-rls-vs-pgvector-for-super`
- **Status**: `r2` (promoted from `r1` starter draft)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Tracking**: `Refs #20785`
- **Companion Deep-Dive**: [`CockroachDB` `v25.2`–`v25.4` LTS & `v26.1` (Jun 2025 – Nov 2026)](./cockroachdb-v252-to-v254-lts-and-v261-2025-2026-c-spann-rabitq-vector-indexing-rls-and-buffered-writes-2026.md)

## 1. Executive Summary

Evaluating **`CockroachDB v25.4` LTS** (latest patch **`v25.4.24`**, released December 16, 2026) against self-hosted **`CloudNativePG` (CNPG) + `pgvector`** for `Super`'s multi-tenant relational and semantic-search plane comes down to two hard inflection points: **commercial licensing** and **single-node RAM ceilings**. In late 2024, Cockroach Labs retired its open Core offering and consolidated onto **CockroachDB Enterprise** under the source-available **CockroachDB Software License**, requiring annual license keys (Paid or qualifying Free) for multi-node clusters and prohibiting third-party DBaaS hosting ([CockroachDB Releases Overview](https://docs.cockroachlabs.com/docs/releases), [Licensing FAQs](https://docs.cockroachlabs.com/docs/stable/licensing-faqs)). By contrast, `CloudNativePG` + PostgreSQL 17 + `pgvector` is fully open-source, runs cleanly on Kubernetes with zero license keys, and handles up to **~5–10M vectors** inside a single primary with ACID joins and native Row-Level Security ([Vector Databases on Kubernetes](https://lucaberton.com/blog/vector-database-kubernetes-qdrant-milvus-pgvector-2026/), [PostgreSQL Is Almost Everything You Need](https://www.sugau.com/blog/postgres-as-everything.html)). For `Super`, **`CloudNativePG` + `pgvector` is the default choice** below ~10M embeddings and single-region write scale; **`CockroachDB v25.4` LTS** only becomes justified when `Super` requires active-active multi-region Raft writes or disk-backed distributed ANN (`C-SPANN` + `RaBitQ`) across tens of millions to billions of tenant vectors.

## 2. Architecture & Evolution

### CockroachDB `v25.4` LTS (`C-SPANN`, `RaBitQ`, GA RLS)

- **Disk-Backed Partitioned ANN (`C-SPANN`)**: Adapts `SPANN` + incremental `SPFresh` onto CockroachDB's Raft-replicated, range-partitioned KV layer with `RaBitQ` quantization so transient SQL pods do not replicate multi-GB in-memory HNSW graphs on startup or failover ([Companion `r2`](./cockroachdb-v252-to-v254-lts-and-v261-2025-2026-c-spann-rabitq-vector-indexing-rls-and-buffered-writes-2026.md)).
- **Hardened Row-Level Security & Patch Cadence (`v25.4.24`, Dec 16, 2026)**: `v25.4.24` aligns RLS function-bypass barriers with PostgreSQL (superuser-only), fixes `FORCE ROW LEVEL SECURITY` interaction with row-level TTL deletion, resolves the `v25.3.0` RLS `LIMIT` `invalid batch limit` bug, and fixes multi-column-family primary/secondary index corruption bugs under `READ COMMITTED` / `REPEATABLE READ` ([What's New in v25.4](https://docs.cockroachlabs.com/docs/releases/v25.4)).

### `CloudNativePG` + PostgreSQL + `pgvector`

- **Kubernetes-Native HA**: `CloudNativePG` manages PostgreSQL primary/standby clusters via CRDs with automated failover, streaming replication, WAL archiving, and rolling upgrades—used as the regional cell primitive in modern Postgres data planes ([Database Infrastructure Glossary](https://xata.io/glossary)).
- **In-Engine HNSW & Hybrid Search**: `pgvector` executes transactional `CREATE INDEX ... USING hnsw` queries alongside standard PostgreSQL B-tree, GIN full-text search, and mature PostgreSQL RLS policies inside a single ACID transaction ([Vector Databases on Kubernetes](https://lucaberton.com/blog/vector-database-kubernetes-qdrant-milvus-pgvector-2026/)).

## 3. Side-by-Side Comparison: Scale, Latency, RLS & Licensing

| Dimension                   | CockroachDB `v25.4.24` LTS (`C-SPANN` + RLS)                                                                                                    | `CloudNativePG` + `pgvector` (HNSW + RLS)                                             | Decision Threshold for `Super`                                                                |
| :-------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------ | :-------------------------------------------------------------------------------------------- |
| Licensing                   | Source-available **CockroachDB Software License** (Enterprise Paid / Free annual renewal; 7-day no-key grace; single-node keyless; no 3P DBaaS) | Permissive open-source (Apache 2.0 CNPG + PostgreSQL License)                         | Choose CNPG whenever zero license-key ops or external tenant DDL is required                  |
| Vector index structure      | Disk-backed range-partitioned `C-SPANN` + `RaBitQ` quantization                                                                                 | Memory-bound in-RAM HNSW graph (or IVFFlat)                                           | Crosses over at **>5–10M vectors** or when HNSW RAM exceeds single-node budget                |
| Query latency profile       | Low tens of ms (distributed KV + disk I/O round-trips)                                                                                          | Sub-10 ms in-RAM at `<5M` vectors; degrades 5–10x vs. dedicated engines at high scale | CNPG wins on single-region low-latency hot sets; `C-SPANN` wins on multi-GB cold/sharded sets |
| Multi-tenant isolation      | GA RLS (with `v25.4.24` PostgreSQL-aligned optimizer barrier + TTL fix) + geo-partitioning                                                      | Mature PostgreSQL RLS + optional cell-per-tenant CNPG clusters                        | CNPG cells give hard blast-radius isolation; CRDB gives single logical multi-region DB        |
| Write topology              | Multi-region active-active Raft consensus                                                                                                       | Single primary writer per CNPG cluster + async/sync read replicas                     | CRDB wins only when multi-region active-active SQL writes are a hard SLA                      |
| Operational failure surface | License expiry throttling (`v24.3+`), Raft leaseholder hotspots, multi-family index edge cases                                                  | HNSW RAM OOM during index builds, vacuum bloat, single-primary write ceiling          | Both need strict connection pooling and tenant-scoped query budgets                           |

## 4. Failure Modes & Operational Risks

1. **License Expiration & Throttling (CockroachDB)**: On `v24.3+` (including `v25.4` LTS), an expired Enterprise Free/Trial license triggers cluster throttling rather than silent continuation, and clusters without a key have only a 7-day grace period ([Licensing FAQs](https://docs.cockroachlabs.com/docs/stable/licensing-faqs)). Any self-hosted `Super` cluster must automate license-expiry alerting well before annual renewal.
2. **RLS + Index/Query Edge Cases**: Even in mature LTS releases, `v25.4.24` had to patch RLS `LIMIT` failures (`invalid batch limit`) and multi-column-family index corruption under `READ COMMITTED` / `REPEATABLE READ` ([What's New in v25.4](https://docs.cockroachlabs.com/docs/releases/v25.4)). Pin `>= v25.4.24` if adopting `v25.4`.
3. **`pgvector` HNSW Memory Cliff & Filtering**: When a `pgvector` HNSW index exceeds available `shared_buffers` + OS page cache, random graph hops thrash NVMe I/O and tail latency spikes sharply. Combining selective tenant RLS filters with HNSW post-filtering can also starve top-K results unless iterative index scans or per-tenant partial/partitioned indexes are used.
4. **Benchmarking Discipline (`1M`–`10M` Embeddings)**: Public head-to-head `C-SPANN` (`RaBitQ`) vs. `pgvector` HNSW Recall@10/p99 numbers vary heavily by dimensionality (e.g., 768 vs. 1536), tenant selectivity, and `ef_search` tuning. Before committing `Super` to either beyond 5M vectors, run a reproducible tenant-filtered `1M` and `10M` benchmark on identical NVMe hardware measuring Recall@10, p95/p99 latency, and index build RAM.

## 5. Cross-Platform, Wasm & Android Implications

- **Wire Compatibility (`pgwire`)**: Both expose PostgreSQL wire protocol (`pgwire`), letting `Super`'s Rust/Go backend drivers and SQL migrations stay largely portable—except for vector DDL (`CREATE VECTOR INDEX` in CRDB vs. `USING hnsw` in `pgvector`) and `SERIAL`/`UUID` primary key strategies.
- **Edge & Mobile Clients**: Neither database should be dialed directly from Android or Wasm browser clients; both sit behind `Super`'s API/edge gateway (with local-first mobile/Wasm caches synced via `id` or SQLite/LTX read replicas).

## 6. Epistemic Classification

- **Verified Facts**:
  - CockroachDB `v25.4.24` (LTS) released December 16, 2026 with RLS superuser-barrier alignment, TTL + `FORCE ROW LEVEL SECURITY` preservation, RLS `LIMIT` bug fix, and multi-column-family index corruption fixes ([What's New in v25.4](https://docs.cockroachlabs.com/docs/releases/v25.4)).
  - Cockroach Labs retired Core in late 2024 to consolidate on CockroachDB Enterprise under the CockroachDB Software License; multi-node clusters require an annual Enterprise Paid/Free or 30-day Trial key (7-day grace; single-node keyless; no 3P DBaaS) ([Releases Overview](https://docs.cockroachlabs.com/docs/releases), [Licensing FAQs](https://docs.cockroachlabs.com/docs/stable/licensing-faqs)).
  - `CloudNativePG` is an open-source Kubernetes operator managing PostgreSQL HA, failover, backups, and rolling updates via CRDs ([Xata Glossary](https://xata.io/glossary)).
- **Vendor / Industry Claims**:
  - `pgvector` practical single-node limit is ~5–10M vectors and queries run 5–10x slower than dedicated vector engines at scale ([Vector Databases on Kubernetes](https://lucaberton.com/blog/vector-database-kubernetes-qdrant-milvus-pgvector-2026/)).
  - `C-SPANN` + `RaBitQ` keeps distributed ANN queries in the low tens of milliseconds while bounding pod RAM ([Companion `r2`](./cockroachdb-v252-to-v254-lts-and-v261-2025-2026-c-spann-rabitq-vector-indexing-rls-and-buffered-writes-2026.md)).
- **Speculation / Open Verification**:
  - Exact Recall@10 and p99 crossover between `C-SPANN` (`RaBitQ`) and `pgvector` HNSW (with `halfvec`/scalar quantization and iterative scan) on `Super`'s tenant-filtered `1M`–`10M` corpus remains unmeasured and requires an in-repo benchmark harness.

## 7. Concrete Relevance to `developing-today/code`

- **`Super`**: Standardize on **`CloudNativePG` + PostgreSQL 17 + `pgvector`** for Phase 1–2 (`<10M` vectors, single-region primary + read replicas, zero licensing friction). Partition large vector tables by `tenant_id` (or isolate enterprise tenants into dedicated CNPG cells) and keep vector DDL abstracted behind a repository trait so `C-SPANN` or Qdrant remains a clean escape hatch above 10M vectors.
- **`id`**: Keep `id`'s local-first sync store decoupled from `Super`'s relational/vector engine; `Super` indexes materialized documents for cross-workspace semantic search while `id` owns offline convergence.
- **Roc & Launchpad**: Launchpad's Kubernetes manifests should provision CNPG `Cluster` CRDs by default (zero external license key management during ephemeral preview/staging environments).
- **Fleet**: Homelab Threadripper Kubernetes nodes can run CNPG + `pgvector` immediately under Apache 2.0/PostgreSQL licenses without CockroachDB telemetry or annual Enterprise Free qualification checks.

## 8. Primary Citations

- [CockroachDB Docs — What's New in `v25.4` (`v25.4.24` LTS, Dec 16, 2026)](https://docs.cockroachlabs.com/docs/releases/v25.4)
- [CockroachDB Docs — Licensing FAQs (CockroachDB Software License)](https://docs.cockroachlabs.com/docs/stable/licensing-faqs)
- [CockroachDB Docs — Releases Overview (Dec 14, 2026)](https://docs.cockroachlabs.com/docs/releases)
- [Vector Databases on Kubernetes: Qdrant vs. Milvus vs. `pgvector` (Jun 2026)](https://lucaberton.com/blog/vector-database-kubernetes-qdrant-milvus-pgvector-2026/)
- [PostgreSQL Is Almost Everything You Need (`CloudNativePG` + `pgvector`)](https://www.sugau.com/blog/postgres-as-everything.html)
- [Xata Database Infrastructure Glossary (`CloudNativePG` Cells)](https://xata.io/glossary)
