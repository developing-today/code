---
slug: cockroachdb-closed-source-alternatives-postgres-spanner-yugabyte-for-fleet
title: "Evaluating Open-Source & GCP-Credit Alternatives to CockroachDB (PostgreSQL + CloudNativePG, Spanner, YugabyteDB) for Fleet & Super"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-06-25"
related_items:
  - cockroachdb-v26-private-repo-shift-dec-2026-pebble-closed-development-and-self-hosted-risk-2026.md
  - spicedb-v156-and-authzed-materialize-ga-sep-2026-caveat-cves-query-planner-and-spanner-gc-2026.md
---

# Evaluating Open-Source & GCP-Credit Alternatives to `CockroachDB` (`PostgreSQL` + `CloudNativePG`, `Spanner`, `YugabyteDB`) for `Fleet` & `Super`

- **Status**: `r2` (Deep Comparative Architecture & Portability Spec)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Tracking**: `Refs #20785`
- **Parent / Related**:
  - [`CockroachDB` `v26.2`–`v26.3+` (Dec 2026) Private-Repo Shift](./cockroachdb-v26-private-repo-shift-dec-2026-pebble-closed-development-and-self-hosted-risk-2026.md)
  - [`SpiceDB` `v1.56` & AuthZed Materialize GA (Sep 2026)](./spicedb-v156-and-authzed-materialize-ga-sep-2026-caveat-cves-query-planner-and-spanner-gc-2026.md)

## 1. Executive Summary

Following Cockroach Labs' December 2026 move of active **`CockroachDB`** (`v26.3+`) and **`Pebble`** development to private repositories (leaving public tags frozen at `v26.2`, EOL April 27, 2027, and `v25.4` LTS, EOL May 3, 2027), self-hosted open-source stacks need a durable SQL tier without enterprise source-access lock-in ([Cockroach Labs Supported Releases](https://docs.cockroachlabs.com/docs/releases), [CockroachDB Private-Repo Audit](./cockroachdb-v26-private-repo-shift-dec-2026-pebble-closed-development-and-self-hosted-risk-2026.md)).

For `developing-today/code` (**`Fleet`**, **`Super`**, and `SpiceDB` datastores), the decision reduces to a clean two-track strategy:

1. **Default Self-Hosted & Homelab Track (`PostgreSQL` + `CloudNativePG`)**: True open-source (PostgreSQL License + CNCF-Sandbox Apache-2.0 operator), full extension ecosystem, lowest operational complexity, and synchronous/quorum single-region HA on Kubernetes/Talos.
2. **GCP-Credit Multi-Region Track (`Google Cloud Spanner` with PostgreSQL Interface)**: External consistency (TrueTime) and zero-ops global availability funded by GCP credits, accessed via `PGAdapter` (`<= 0.2 ms` proxy overhead) or native Spanner drivers ([Google Cloud Spanner — PostgreSQL Interface](https://docs.cloud.google.com/spanner/docs/postgresql-interface)).
3. **Self-Hosted Multi-Region Escape Hatch (`YugabyteDB`)**: Apache-2.0 distributed PostgreSQL-compatible SQL (Raft-sharded tablets + YSQL query layer) reserved strictly for workloads that outgrow single-leader PostgreSQL writes without wanting GCP lock-in ([Yugabyte — CloudNativePG vs. YugabyteDB](https://www.yugabyte.com/blog/cloudnativepg-versus-yugabytedb/)).

## 2. Comparative Architecture Matrix

| Dimension                               | `PostgreSQL` + `CloudNativePG`                                                    | `YugabyteDB` (YSQL)                                                                | `Google Cloud Spanner` (PG Interface)                                                                 |
| :-------------------------------------- | :-------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------- | :---------------------------------------------------------------------------------------------------- |
| **License / Source Model**              | PostgreSQL License + Apache-2.0 CNCF operator                                     | Apache-2.0 core (open-source distributed SQL)                                      | Proprietary fully managed GCP service                                                                 |
| **Write Topology**                      | Single primary writer + physical streaming replicas                               | Shared-nothing, Raft-sharded tablets (multi-node writes)                           | Distributed Paxos splits + TrueTime external consistency                                              |
| **Failover & RPO**                      | Reactive promotion (seconds of write pause); RPO=0 only with `synchronous_commit` | Automatic Raft leader election (transparent, RPO=0)                                | Transparent managed Paxos failover (RPO=0)                                                            |
| **PostgreSQL Compatibility**            | 100% native PostgreSQL (extensions, triggers, stored procs, `pg_stat_*`)          | High YSQL compatibility (reuses PostgreSQL query layer; some DDL/lock differences) | Subset of PG dialect via `PGAdapter` (`<= 0.2 ms` overhead); **no extensions, UDTs, or stored procs** |
| **Operational Burden**                  | Low–Moderate (declarative Kubernetes CRD, automated backups)                      | High on self-hosted clusters (Raft rebalancing, tablet tuning, 3+ nodes)           | Minimal (fully managed; GCP IAM + Spanner Studio)                                                     |
| **Best Fit in `developing-today/code`** | Homelab Talos, dev/CI, single-region `Fleet` & `Super`                            | Self-hosted multi-AZ/multi-region write scale without cloud lock-in                | GCP-credit-backed global `Fleet` metadata & `SpiceDB` datastore                                       |

## 3. Zero-Vendor-Lock Portable DDL Subset (`PostgreSQL` ↔ `CloudNativePG` ↔ `Spanner` PG)

Because Google Cloud Spanner's PostgreSQL interface deliberately omits **PostgreSQL extensions, user-defined data types (UDTs), user-defined stored procedures/functions, and `pgAdmin`-style administrative commands** ([Spanner PostgreSQL Interface](https://docs.cloud.google.com/spanner/docs/postgresql-interface), [Spanner PG Known Issues](https://docs.cloud.google.com/spanner/docs/reference/postgresql/known-issues-postgresql-interface)), `Fleet` and `Super` migrations can stay 100% portable between self-hosted `CloudNativePG` and GCP `Spanner` by enforcing a strict **Portable SQL Subset**:

- **Allowed Types**: `bigint`, `boolean`, `bytea`, `double precision`, `jsonb`, `numeric`, `text` (`varchar`), `timestamptz`, `date`. Avoid custom `CREATE TYPE` enums (use `text` + `CHECK` constraints or integer codes) and avoid extension types (`citext`, `ltree`, `postgis`, `pgvector`) in core portable schemas.
- **Primary Keys**: Require explicit primary keys on every table using **UUIDv4 / random 64-bit IDs or composite tenant-prefixed keys**—never monotonically increasing `SERIAL` / `IDENTITY` sequences on hot write tables, which create single-split write hotspots in Spanner and YugabyteDB.
- **Logic Placement**: Keep business logic, validation, and triggers in the Rust application layer (`sqlx` / `tokio-postgres`), never in PL/pgSQL stored procedures or `CREATE TRIGGER` hooks.
- **Schema Limits & Migrations**: Keep single DDL statements and total schema definitions well under Spanner's **10 MiB DDL limit** and batch mutations under **80,000 mutations / 100 MiB per commit** ([Spanner Quotas & Limits](https://docs.cloud.google.com/spanner/quotas)). Run migrations via idempotent forward-only SQL scripts tested in CI against both vanilla PostgreSQL and the local **Spanner Emulator**.

## 4. Multi-Region Threshold: When `Fleet` Actually Needs Raft/Paxos vs. `CloudNativePG`

Distributed consensus databases pay a mandatory cross-AZ/cross-region RTT tax on every write quorum. Use concrete operational thresholds rather than premature distribution:

| Threshold Metric               | Stay on `PostgreSQL` + `CloudNativePG`                                       | Move to `Spanner` (GCP Credits) or `YugabyteDB`                                                              |
| :----------------------------- | :--------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------- |
| **Sustained Write Throughput** | `< 10,000` OLTP writes/sec (fits comfortably on one NVMe primary)            | `> 10,000–25,000` sustained writes/sec or horizontal shard growth                                            |
| **Failover RTO / RPO**         | Tolerates `5–30 s` failover window; RPO=0 via 1 sync replica inside 1 region | Requires `< 5 s` transparent multi-AZ/multi-region failover with strict RPO=0                                |
| **Geographic Write Locality**  | Single home region + read replicas / CDN edge caching (`Cloudflare`)         | Active-active multi-region writes with external/linearizable consistency                                     |
| **Dataset Size per Node**      | `< 2–4 TiB` (clean `pg_basebackup` / WAL archiving)                          | `> 4 TiB` requiring automatic range/hash sharding (Spanner: up to `10 TiB/node` or `1024 GiB` per `100` PUs) |

## 5. Trade-Offs, Failure Modes & Performance Notes

- **`CloudNativePG` Failure Modes**: Asynchronous read replicas carry non-zero replication lag (eventual read consistency and potential RPO loss on ungraceful primary loss unless synchronous replication is explicitly enabled); single-writer ceiling requires connection pooling (`PgBouncer`) at high client concurrency ([Yugabyte — CloudNativePG vs. YugabyteDB](https://www.yugabyte.com/blog/cloudnativepg-versus-yugabytedb/)).
- **`Spanner` PG Interface Failure Modes**: Drivers, ORMs, and `PGAdapter` cache schema metadata across DDL updates ([Spanner PG Known Issues](https://docs.cloud.google.com/spanner/docs/reference/postgresql/known-issues-postgresql-interface)); egress fees and GCP lock-in are real if credits expire; analytical OLAP scans belong in BigQuery/DuckDB rather than Spanner OLTP nodes ([TiDB 2026 SaaS Database Comparison](https://www.pingcap.com/compare/best-databases-for-saas-applications-at-scale/)).
- **`YugabyteDB` Failure Modes**: Higher RAM/CPU baseline per node (3-node minimum for Raft quorum) and distributed transaction latency spikes on cross-tablet joins if tables are not co-located.

## 6. Cross-Platform, Wasm & Android Implications

- All three options are server-side SQL tiers accessed over the PostgreSQL wire protocol (`PGAdapter` for Spanner) or HTTP/gRPC edge APIs—never embedded directly in Android or Wasm clients.
- `id` mobile/browser clients continue using local-first SQLite/CRDT storage and sync only delta snapshots against `Fleet` APIs, keeping client binaries 100% decoupled from whether `Fleet` runs on `CloudNativePG`, `Spanner`, or `YugabyteDB`.

## 7. Evidence Discipline (Verified Facts vs. Vendor Claims vs. Speculation)

- **Verified Facts**:
  - Spanner's PostgreSQL interface omits PostgreSQL extensions, user-defined data types, user-defined stored procedures, and `pgAdmin`; `PGAdapter` adds at most `0.2 ms` latency; Spanner enforces `100 MiB` commit size, `80,000` mutations/commit, `10 MiB` DDL size, and `10 TiB/node` (or `1024 GiB` per `100` PUs) storage limits ([Spanner PG Interface](https://docs.cloud.google.com/spanner/docs/postgresql-interface), [Spanner Quotas](https://docs.cloud.google.com/spanner/quotas)).
  - `CloudNativePG` is a CNCF-Sandbox Kubernetes operator managing PostgreSQL primary/replica streaming replication; `YugabyteDB` is an Apache-2.0 Raft-sharded distributed PostgreSQL-compatible database ([Yugabyte Comparison](https://www.yugabyte.com/blog/cloudnativepg-versus-yugabytedb/)).
- **Vendor Claims**:
  - Yugabyte's characterization of "full PostgreSQL compatibility" and zero-downtime transparent failover comes from Yugabyte's own comparison blog; real-world migrations still require testing locks, advisory locks, and schema-change latency.
- **Speculation / Open Questions**:
  - Whether a community fork of `CockroachDB v26.2` / `Pebble` will gain sustained maintainer velocity in 2027; `Fleet` should not bet its production SQL tier on an unproven fork when `CloudNativePG` and `Spanner` already exist.

## 8. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`Fleet` & `SpiceDB`**: Default homelab/Talos deployments to **`PostgreSQL` + `CloudNativePG`** (with 1 synchronous replica for RPO=0), and use **`Google Cloud Spanner` (PostgreSQL interface + `PGAdapter`)** for GCP-credit-backed multi-region `Fleet` control planes and `SpiceDB` authorization datastores.
- **`Super` & `Launchpad`**: Enforce the Portable DDL Subset in CI so `Super` catalog metadata, leaderboards, and `Launchpad` tenant state run identically against local `PostgreSQL` in dev/homelab and `Spanner` in GCP.
- **`id` & `Roc`**: Keep `id` graph sync endpoints and `ROC Arcade` high-score ingestion behind standard Rust `sqlx` traits targeting the portable subset—zero CockroachDB-specific SQL (`AS OF SYSTEM TIME`, `INTERLEAVE` dialects, or `crdb_internal`) in application queries.

## 9. Primary Citations

- [Google Cloud Documentation — PostgreSQL Interface for Spanner](https://docs.cloud.google.com/spanner/docs/postgresql-interface)
- [Google Cloud Documentation — Known Issues in the PostgreSQL Interface for Spanner (Dec 14, 2026)](https://docs.cloud.google.com/spanner/docs/reference/postgresql/known-issues-postgresql-interface)
- [Google Cloud Documentation — Spanner Quotas & Limits (Dec 17, 2026)](https://docs.cloud.google.com/spanner/quotas)
- [Yugabyte Blog — CloudNativePG versus YugabyteDB](https://www.yugabyte.com/blog/cloudnativepg-versus-yugabytedb/)
- [Cockroach Labs Docs — Supported Releases](https://docs.cockroachlabs.com/docs/releases)
- [TiDB — Best Databases for SaaS Applications 2026](https://www.pingcap.com/compare/best-databases-for-saas-applications-at-scale/)
- [ClickHouse Engineering — Alternatives to Cloud SQL for PostgreSQL in 2026 (Nov 24, 2026)](https://clickhouse.com/resources/engineering/cloud-sql-postgres-alternatives)
