# Neon Serverless Postgres (2025–2026): Rust Pageserver, Paxos Safekeeper WAL, Tenant Sharding, gRPC Page API, and Databricks Lakebase

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r2` (Deep Dive)
- **Batch**: `research-library-lane4-b046-v1`
- **Last Verified**: 2026-12-23
- **Issue Reference**: `Refs #20785`

## Executive Summary

[Neon](https://dbdb.io/db/neon) (originally _Zenith_, renamed in 2022) is an open-source (`Apache v2` + PostgreSQL License) disaggregated PostgreSQL storage engine written in **Rust** and **C** that separates stateless PostgreSQL compute from a multi-tenant, copy-on-write storage tier. On May 14, 2025, Neon announced it was joining **Databricks**, where its managed Postgres offering is now also branded **Lakebase Postgres** while Neon continues operating Free, Launch, and Scale plans under its own name ([Postgres.ai DBLab vs Neon comparison, Nov 2026](https://postgres.ai/compare/dblab-vs-neon); [DBDB Neon Profile](https://dbdb.io/db/neon)).

Across 2024–2026, the open-source `neondatabase/neon` engine evolved beyond single-pageserver-per-tenant limits: the **Storage Controller** (formerly _attachment service_) introduced **tenant sharding** across multiple pageservers, a parallel **gRPC Page API** (`pageserver/page_api/`, `pageserver/client_grpc/`) began superseding the legacy libpq page protocol, **GCS** joined S3-compatible object storage backends, and active academic work such as **UB-Pool** ([arXiv:2612.35121v1, Dec 21, 2026](https://arxiv.org/html/2612.35121v1)) is targeting shared-page-pool read efficiency across branching timelines ([Neon Architecture Discussion #1770](https://github.com/neondatabase/neon/discussions/1770); [Neon Repository Lore](https://factory.com/open-source-wikis/neon?page=lore.md)).

## Disaggregated Storage Architecture

| Layer                           | Implementation                                                                   | Role & Consensus / Durability Model                                                                                                                                                                                  |
| :------------------------------ | :------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Compute Node**                | Modified PostgreSQL fork (`vendor/postgres-v17/` + `pgxn/neon` `smgr` extension) | Stateless SQL execution (MVCC, 2PL, SSI, B+Tree, standard `libpq`); replaces local disk `smgr` with remote `GetPage@LSN` calls                                                                                       |
| **Safekeeper Cluster**          | Rust (`safekeeper/`, formerly `walkeeper`)                                       | Runs **Paxos** across 3 nodes to durably persist streamed WAL before commit acknowledgement                                                                                                                          |
| **Pageserver**                  | Rust (`pageserver/`)                                                             | Multi-tenant LSM-style storage service ingesting WAL from Safekeepers; writes **delta layers** (WAL entries) and **image layers** (8 KB Postgres pages), both indexed by on-disk B+Trees, and tiers layers to S3/GCS |
| **Storage Controller & Broker** | Rust (`storage_controller/`, `storage_broker/`)                                  | Cluster-wide shard placement, tenant-shard reconciliation (`tenant_shard.rs`), and pub/sub coordination between Safekeepers and Pageservers                                                                          |
| **Proxy & Serverless Driver**   | Rust (`proxy/`) + pure TypeScript driver                                         | Stateless TLS termination supporting `libpq`, WebSockets, and single-flight HTTP SQL queries for edge/serverless runtimes lacking raw TCP                                                                            |
| **Storage Scrubber**            | Rust (`storage_scrubber/`)                                                       | Dedicated garbage collector for orphaned remote object-storage layers                                                                                                                                                |

Sources: [DBDB Neon Profile](https://dbdb.io/db/neon), [Neon Repository Lore](https://factory.com/open-source-wikis/neon?page=lore.md).

## 2025–2026 Evolution & Design Trade-Offs

### 1. Tenant Sharding & Multi-Pageserver Scale-Out

- Historically, a single tenant mapped to one Pageserver, creating a vertical bottleneck on hot timelines. Neon's 2024–2025 sharding rollout added shard identifiers in `pageserver_api`, sharding-aware compute clients, and Storage Controller reconciliation, allowing multiple Pageservers to serve the same tenant data ([Neon Architecture Discussion #1770](https://github.com/neondatabase/neon/discussions/1770); [Neon Repository Lore](https://factory.com/open-source-wikis/neon?page=lore.md)).
- As noted by maintainer Heikki Linnakangas in August 2025, multiple Pageservers can serve identical data, though client-side load balancing across read replicas remains a follow-up area ([Neon Architecture Discussion #1770](https://github.com/neondatabase/neon/discussions/1770)).

### 2. Copy-on-Write Branching & Cost Model

- Child branches share parent immutable layers and store only written deltas. Neon claims instant copy-on-write cloning without adding load to the parent compute (_vendor-documented behavior_), with idle branch computes scaling to zero and resuming on next query ([Postgres.ai DBLab vs Neon](https://postgres.ai/compare/dblab-vs-neon)).
- **Managed Pricing Benchmarks (Nov 2026)**: Free tier ($0, 100 projects, 10 branches/project); Launch ($0.106/CU-hr, 10 included branches, 7-day history); Scale ($0.222/CU-hr, 25 included branches, 30-day history); storage at $0.35/GB-month and extra branches at $1.50/branch-month ([Postgres.ai DBLab vs Neon](https://postgres.ai/compare/dblab-vs-neon)).
- **Beta Branching Features**: Anonymized branches (via PostgreSQL Anonymizer; cannot be reset to parent or restored) and schema-only branches ([Postgres.ai DBLab vs Neon](https://postgres.ai/compare/dblab-vs-neon)).

### 3. Failure Modes & Self-Hosting Reality Check

- **Production Self-Hosting Gap**: While `neondatabase/neon` is open-source (`Apache v2`) and ships `neon_local` for local development (plus community charts like KubeBlocks `neon 1.2.0-alpha.0`), Neon's official documentation does **not** document or support self-hosting the full control plane in production ([Postgres.ai DBLab vs Neon](https://postgres.ai/compare/dblab-vs-neon); [Artifact Hub KubeBlocks Neon](https://artifacthub.io/packages/helm/kubeblocks/neon/1.2.0-alpha.0)).
- **Read-Replica Lag & Layer Retention**: If a read-only compute falls behind the primary's WAL replay, the Pageserver must retain older page versions to satisfy historical LSN reads, increasing storage pressure ([Neon Architecture Discussion #1770](https://github.com/neondatabase/neon/discussions/1770)).
- **Proxy Statefulness**: Although horizontally scalable, the proxy holds active TCP/WebSocket client connections; a proxy crash drops in-flight sessions.
- **Branching Cache Amplification**: Independent computes per branch duplicate local buffer pools; recent research (UB-Pool, Dec 2026) demonstrates shared page pools across branching computes to curb redundant Pageserver fetches ([arXiv:2612.35121v1](https://arxiv.org/html/2612.35121v1)).

## Cross-Platform, Edge & Relevance to `developing-today/code`

1. **Cloudflare Workers / Edge Compatibility**: Neon's pure TypeScript serverless driver tunnels Postgres wire traffic over WebSockets and single-flight HTTP SQL—an attractive pattern for Cloudflare Workers (`launchpad` / `super`) where raw TCP pooling is constrained.
2. **Self-Hosted Homelab / Talos Decision**: Because Neon lacks production self-hosting docs and requires a forked Postgres + multi-service Rust storage fleet, **CloudNativePG + LINSTOR/DRBD** remains the lower-risk default for self-hosted Postgres on our Talos cluster, while Neon/Lakebase is best evaluated for ephemeral PR preview branches or managed serverless tiers. See [CloudNativePG 1.28–1.30](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md) and our companion starter [Neon Pageserver vs. CloudNativePG & LINSTOR for Branching Postgres on Talos and R2](./neon-pageserver-vs-cloudnativepg-and-linstor-for-branching-postgres-on-talos-and-r2-2026.md).

## Related Research

- **Companion `r1` Starter**: [Neon Pageserver vs. CloudNativePG & LINSTOR for Branching Postgres on Talos and R2 (2026)](./neon-pageserver-vs-cloudnativepg-and-linstor-for-branching-postgres-on-talos-and-r2-2026.md)
- **Existing Lane 4 Cross-Links**:
  - [CloudNativePG 1.28–1.30 (2025–2026): Lease Failover, Image Catalog Extensions, DatabaseRole CRD & CVE-2026-44477](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
  - [CockroachDB 25.2–25.4 LTS & 26.1 (2025–2026)](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md)
  - [YugabyteDB 2025.2 LTS & 2026.1 STS](./yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md)
  - [Zero 1.0 vs. ElectricSQL Local-First Postgres Sync (2026)](../software-tools/zero-10-vs-electricsql-local-first-postgres-sync-2026.md)
