# Citus 13.0 to 15.0 (2025–2026): PG17–PG19 Distributed PostgreSQL, MX-Safe Restore Points, Sorted-Merge `ORDER BY`, `REPACK`, and Oct 2026 Security Hardening vs. CockroachDB, Spanner & Multigres for `fleet` and `super`

- **Catalog Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`doc/living/research-catalog/databases-authz-infra/`)
- **Program Alignment**: Research Library (`#20785`), `fleet`, `super`, `launchpad`, Talos Linux / Kubernetes storage & PostgreSQL stack
- **Audit Date**: 2026-12-28
- **Status**: Active reference (multi-shard distributed PostgreSQL extension)

## Executive Summary

**Citus** (`citusdata/citus`, **AGPL-3.0**, 12.9k GitHub stars) transforms standard upstream PostgreSQL into a horizontally sharded distributed database purely as a native C extension (`shared_preload_libraries = 'citus'`). Across 2025–2026, Citus shipped three major generations—**13.0** (Jan 2025, PG17), **14.0–14.4.1** (Feb–Dec 2026, PG18), and **15.0** (Dec 18, 2026, **PG19**)—closing long-standing operational gaps in multi-writer (MX) point-in-time recovery, multi-shard query execution, large-schema metadata sync, and security isolation.

For `fleet`, `super`, and `launchpad`, Citus occupies a distinct architectural slot between single-node PostgreSQL (CloudNativePG / AlloyDB / Neon) and clean-sheet distributed SQL engines (CockroachDB, Google Spanner, YugabyteDB): it preserves **100% native PostgreSQL extensions** (PostGIS, `pgvector`, Apache AGE, columnar compression) and single-shard local execution speed, in exchange for explicit distribution-key or schema-based sharding discipline, 2PC cross-shard latency, and an **AGPL-3.0** license boundary.

## Release Evolution: Citus 13.0 → 14.x → 15.0 (2025–Dec 2026)

| Release                   | Date                  | Supported PG Majors       | Headline Capabilities & Hardening                                                                                                                                                                                                                                                                       |
| :------------------------ | :-------------------- | :------------------------ | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **Citus 13.0 / 13.1**     | Jan 22 / May 30, 2025 | PG 15–17                  | PG17 support (`JSON_TABLE()`, `MERGE ... WHEN NOT MATCHED BY SOURCE`, `EXPLAIN (MEMORY, SERIALIZE)`), identity/exclusion/access-method propagation on distributed partitioned tables, `sslnegotiation` via `citus.node_conn_info`, and `citus_stat_counters` (`#7917`).                                 |
| **Citus 14.0**            | Feb 9, 2026           | PG 16–18 (drops PG15)     | PG18 support (AIO subsystem for shard scans/vacuum, virtual generated columns `#8346`, temporal `WITHOUT OVERLAPS`/`PERIOD`, `RETURNING old./new.`, `CREATE FOREIGN TABLE ... LIKE`) and **MX-Safe Restore Points** (`citus_create_restore_point()`).                                                   |
| **Citus 14.1 / 14.2**     | May–Mid 2026          | PG 16–18                  | `14.1` (May 15, 2026): schema-based sharding DDL from **any node** + cluster-change blocking functions for consistent snapshot backups. `14.2`: avoids unnecessary coordinated transactions on eligible single-statement, single-shard procedures.                                                      |
| **Citus 14.3.0 / 13.5.0** | Oct 23, 2026          | PG 16–18 / 15–17          | **Sorted-merge multi-shard `ORDER BY`** (`#8529`, `#8584`), small-batch adaptive executor fetches (`#5195`), `citus.enable_or_clause_arm_pruning` (`#8642`), **security hardening** (`#8942`/`#8944`/`#8946`/`#8809`/`#8810`), and `RELCACHE_FORCE_RELEASE` UAF fix (`#8477`).                          |
| **Citus 14.4.1**          | Dec 4, 2026           | PG 16–18                  | Clone promotion consistency, orphaned-resource cleanup, and preserved historical Citus/columnar SQL upgrade/downgrade paths.                                                                                                                                                                            |
| **Citus 15.0**            | Dec 18, 2026          | **PG 17–19** (drops PG16) | **PostgreSQL 19.0 support**, built-in nonconcurrent `REPACK` propagation, **set-based metadata sync** for large schemas, parallel colocated-shard transfer enabled by default, nested recurring outer join fix (`#8842`), and rejecting unsafe shard moves after DML in the same transaction (`#9005`). |

_Sources: [Citus 13.0 Release Notes](https://www.citusdata.com/updates/v13-0/), [Citus 14.0 Release Notes](https://www.citusdata.com/updates/v14-0/), [Citus 15.0 Release Notes](https://www.citusdata.com/updates/v15-0/), [Microsoft Community Hub (Dec 18, 2026)](https://techcommunity.microsoft.com/blog/adforpostgresql/postgresql-19-support-in-citus-15/4583652), [citusdata/citus Releases](https://github.com/citusdata/citus/releases), and [CHANGELOG.md](https://github.com/citusdata/citus/blob/main/CHANGELOG.md)._

## Deep Technical Architecture & 2026 Milestones

### 1. Distribution Models: Hash/Colocated Sharding, Reference Tables & Schema-Based Sharding

Citus supports three complementary table placement modes inside a single PostgreSQL cluster ([Percona, Aug 2025](https://www.percona.com/blog/deep-diving-the-citus-distribution-models-along-with-shard-balancing-read-scaling/)):

- **Distributed (Hash-Sharded) Tables**: Rows are hashed on a chosen `distribution_column` (typically `tenant_id` or `org_id`), and tables sharing a colocation group keep matching tenant shards on the same worker node so joins and foreign keys execute locally in a single network hop.
- **Reference Tables**: Small lookup/metadata tables replicated synchronously across every worker node via 2PC so distributed tables can join against them with zero cross-node shuffles.
- **Schema-Based Sharding (`citus_schema_distribute()`)**: Assigns each microservice or tenant schema as an independent co-located unit on a worker node, allowing applications to scale out by switching `search_path` without rewriting every table to carry a `tenant_id` column. Citus `14.1` extended this so schema-based sharding DDL can be issued from **any node** in MX clusters.

### 2. MX-Safe Restore Points (Citus 14.0) & Consistent Cluster PITR

In multi-writer (MX) Citus clusters where metadata workers can commit 2PC transactions independently, earlier `citus_create_restore_point()` calls only blocked writes on the coordinator—risking divergent transaction visibility across worker nodes during Point-in-Time Recovery (PITR). Citus `14.0` ([Release Notes](https://www.citusdata.com/updates/v14-0/)) solves this without draining in-flight transactions:

1. Opens coordinated transactions across all remote connections.
2. Acquires `ExclusiveLock` on `pg_dist_node`, `pg_dist_partition`, and `pg_dist_transaction` locally, and `ExclusiveLock` on `pg_dist_transaction` across all remote metadata nodes in parallel.
3. Creates restore points on all nodes in parallel while holding those locks—ensuring prepared transactions with commit records commit on recovery and those without roll back consistently—then releases locks via implicit `ROLLBACK` while returning the coordinator `pg_lsn`.

### 3. Multi-Shard Query Execution, PG18 AIO & PG19 `REPACK` (Citus 14.3–15.0)

- **Sorted-Merge Multi-Shard `ORDER BY` (`14.3.0`, `#8529`/`#8584`)**: Pushes sorting to worker shards and streams results through a coordinator merge instead of materializing an extra top-level `Sort` node on the coordinator.
- **Per-Shard `OR`-Clause Arm Pruning (`14.3.0`, `#8642`)**: Enabled via `citus.enable_or_clause_arm_pruning`, avoiding full-cluster fan-out on multi-tenant `OR` predicates.
- **PG18 Async I/O + PG19 `REPACK` (`14.0` / `15.0`)**: Citus inherits PostgreSQL 18's asynchronous I/O subsystem for shard-heavy sequential scans, bitmap heap scans, and vacuuming, and in `15.0` propagates PostgreSQL 19's built-in nonconcurrent `REPACK` to distributed shard placements (note: `REPACK (CONCURRENTLY)` is **not** supported on distributed tables, so `REPACK` requires a maintenance window).
- **Set-Based Metadata Sync & Parallel Colocated Transfers (`15.0`)**: Batches metadata writes into set-based statements with periodic coordinator cache flushes (preventing OOM/round-trip blowups on clusters with thousands of schemas/tables) and enables parallel colocated-shard transfer by default.

### 4. October 2026 Security Floor (`14.3.0` / `13.5.0`)

Clusters running Citus must treat **`14.3.0+`** (or **`13.5.0+`** on PG15–17, or **`15.0`** on PG17–19) as the mandatory minimum security floor due to four hardening fixes shipped October 23, 2026 ([Releases](https://github.com/citusdata/citus/releases)):

- **Empty `search_path` for internal SPI queries** (`#8944` / `#8943`), eliminating caller `search_path` injection vectors.
- **Restricted owner execution of replayed object definitions** (`#8946` / `#8945`).
- **Superuser-only internal metadata cleanup** (`#8942` / `#8941`).
- **Quoting `EXTRACT` field names** in rewritten queries (`#8809` / `#8810`) to prevent SQL injection.

## Strategic Comparison: Citus 15.0 vs. CockroachDB, Google Spanner & Multigres/PgDog

| Dimension                   | Citus 15.0 (AGPL-3.0)                                                         | Multigres / PgDog (Vitess-Style PG)                       | CockroachDB 26.x                                   | Google Cloud Spanner                                 |
| :-------------------------- | :---------------------------------------------------------------------------- | :-------------------------------------------------------- | :------------------------------------------------- | :--------------------------------------------------- |
| **Architecture**            | Native C extension inside upstream PostgreSQL 17–19                           | External proxy/Vitess-style router over PG instances      | Clean-sheet Raft + Pebble KV with PG wire protocol | Global TrueTime + Paxos managed service              |
| **PG Extension Ecosystem**  | **100% native** (PostGIS, `pgvector`, Apache AGE, columnar)                   | Native per-shard PG extensions, proxy-limited cross-shard | No native C PG extensions                          | No native C PG extensions (GoogleSQL + PG interface) |
| **Sharding Transparency**   | Explicit `distribution_column` or schema-based sharding                       | Explicit vindex/sharding key in proxy layer               | Automatic range splits & rebalancing               | Automatic split management                           |
| **Cross-Shard Consistency** | 2PC across workers; MX-Safe Restore Points for PITR                           | 2PC / best-effort depending on router                     | Serializable by default (Raft + HLC)               | External consistency (TrueTime)                      |
| **HA & Failover**           | External per-node HA (e.g., CloudNativePG / Patroni / Azure Cosmos DB for PG) | External per-shard PG HA                                  | Built-in multi-region Raft failover                | Built-in multi-region synchronous Paxos              |
| **License / Hosting**       | **AGPL-3.0** (self-hostable on Talos/K8s or Azure managed)                    | Apache-2.0 / MIT (varies by component)                    | BSL / Enterprise                                   | Proprietary GCP managed                              |

## Operational Failure Modes & Upgrade Constraints

- **Separate PG & Citus Upgrades**: Citus `15.0` supports **PG 17–19 only** (dropping PG 16). Because PostgreSQL major upgrades and Citus extension upgrades are separate steps, PG 16 clusters must first upgrade to PG 17/18 on Citus `14.x` before moving to Citus `15.0`.
- **Same-Transaction DML + Shard Move Rejection**: Citus `15.0` (`#9005`) explicitly rejects shard moves after data modifications inside the same transaction; rebalance orchestration must run out-of-band.
- **No Built-In Consensus Failover**: Unlike CockroachDB or Spanner, Citus shards rely on underlying PostgreSQL streaming replication (e.g., CloudNativePG or Patroni on Talos/LINSTOR) for node HA.
- **AGPL-3.0 Compliance**: Modifying Citus C source and exposing it as a network service triggers AGPL-3.0 source-disclosure obligations (unmodified self-hosting for internal `fleet`/`super` workloads avoids modification triggers, but requires clear boundary tracking).

## Actionable Relevance for `developing-today/code` (`fleet`, `super`, `launchpad`)

1. **Multi-Tenant `fleet` / `launchpad` Scale-Out Path**: If `fleet` or `launchpad` outgrows single-primary CloudNativePG on Talos Linux while relying heavily on native PostgreSQL extensions (`pgvector`, Apache AGE, RLS), **Citus 15.0 schema-based sharding** offers a lower-rewrite horizontal scale-out path than migrating to CockroachDB—provided tenant boundaries align cleanly to schemas or `tenant_id`.
2. **Enforce Citus `14.3.0+` / `15.0` Security Floor & MX-Safe Restore Points**: Any future Talos/Kubernetes Citus deployment should pin `>= 14.3.0` (or `15.0` on PG 17–19) for the Oct 2026 SPI `search_path` / `EXTRACT` SQLi fixes and wire `citus_create_restore_point()` into scheduled Barman/R2 backup hooks.
3. **Prefer CockroachDB or Spanner When Cross-Region Active-Active Consensus Dominates**: For globally distributed, multi-region active-active workloads without heavy PG C-extension dependencies (e.g., global AuthZ/ReBAC or `super` control-plane state), CockroachDB `26.x` or Google Spanner remain superior due to built-in Raft/Paxos failover and transparent range splitting.

## Related Research Catalog Entries

- [Multigres 0.1, OrioleDB & PgDog (2026): Vitess-Style Postgres Sharding & Undo MVCC vs. CockroachDB and Spanner for `fleet` and `super`](./multigres-01-orioledb-and-pgdog-2026-vitess-style-postgres-sharding-undo-mvcc-vs-cockroachdb-and-spanner-for-fleet-and-super-2026.md)
- [CockroachDB 26.2 LTS / 26.4 GA & Spanner Omni (2026 Refresh)](./cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md)
- [YugabyteDB 2025.2 LTS vs. CockroachDB & Spanner for `fleet`](./yugabytedb-2025-2-lts-vs-cockroachdb-and-spanner-for-fleet.md)
- [GCP AlloyDB for PostgreSQL & AlloyDB Express (2025–2026): PG19 Preview, ScaNN, Omni Operator 1.9.0 vs. Cloud SQL & CloudNativePG](./gcp-alloydb-for-postgresql-and-alloydb-express-2025-2026-pg19-preview-z4d-scann-memory-estimator-omni-operator-190-and-vs-cloud-sql-and-cloudnativepg-for-fleet-and-launchpad-2026.md)
- [Neon Pageserver vs. CloudNativePG & LINSTOR for Branching Postgres on Talos & R2](./neon-pageserver-vs-cloudnativepg-and-linstor-for-branching-postgres-on-talos-and-r2-2026.md)
- [Apache AGE 1.6 to 1.8 (2025–2026): PG18 RLS & Composite Loaders vs. PG19 SQL/PGQ, Spanner Graph & Neo4j](./apache-age-16-to-18-2025-2026-pg18-rls-composite-vertex-edge-copy-loader-and-vs-postgresql-19-sql-pgq-spanner-graph-and-neo4j-for-atlas-and-fleet-2026.md)
