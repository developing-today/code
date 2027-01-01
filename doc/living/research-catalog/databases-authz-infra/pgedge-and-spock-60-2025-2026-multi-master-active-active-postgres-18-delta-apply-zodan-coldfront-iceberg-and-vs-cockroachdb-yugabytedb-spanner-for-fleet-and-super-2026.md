# pgEdge & Spock `6.0` (2025–2026): Multi-Master Active-Active PostgreSQL `18`, `delta_apply`, ZODAN, ColdFront `1.0` Iceberg, and Comparison vs. CockroachDB, YugabyteDB, and Spanner for `Fleet` and `Super` (2026)

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`lane4-b222`)
- **Last verified**: 2026-12-31
- **Tracking**: `Refs #20785`
- **Primary targets**: `Fleet`, `Super`, `Launchpad`, CloudNativePG / Talos Kubernetes, GCP & Cloudflare Edge
- **Related catalog notes**:
  - [Spanner Omni Developer vs. CockroachDB `26.4` Self-Hosted Eval for `Fleet` and `Super`](./spanner-omni-developer-vs-cockroachdb-264-self-hosted-eval-for-fleet-and-super.md)
  - [YugabyteDB `2025.2` LTS vs. CockroachDB and Spanner for `Fleet`](./yugabytedb-2025-2-lts-vs-cockroachdb-and-spanner-for-fleet.md)
  - [YugabyteDB `2026.1.1`: YSQL Connection Manager GA, Aeon Autoscaling, Resource Governance, and AMP Agentic Multitenant Postgres](./yugabytedb-202611-ysql-connection-manager-ga-aeon-autoscaling-resource-governance-and-amp-agentic-multitenant-postgres-for-fleet-and-super-2026.md)
  - [Turso Sync (2026): Logical CDC Push/Pull, Partial Sync, Last-Push-Wins, `CVE-2026-85698`, and vs. Embedded Replicas](./turso-sync-2026-logical-cdc-push-pull-partial-sync-last-push-wins-cve-2026-85698-and-vs-embedded-replicas-powersync-zero-and-evolu-for-id-launchpad-and-fleet-2026.md)
  - [Turso `0.8.4` and Turso Cloud: MVCC `BEGIN CONCURRENT`, Native Encryption, and BYOK (2026)](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md)
  - [XTDB `v2.0`–`v2.2.1` (2025–2026): Bitemporal SQL, Arrow ADBC/Flight SQL, Postgres 17 CDC, and Time-Cell Compaction](./xtdb-v20-to-221-2025-2026-bitemporal-sql-arrow-adbc-flight-sql-postgres-17-cdc-pipelined-leader-election-and-time-cell-compaction-for-fleet-and-atlas-2026.md)
  - [Vitess `24` MySQL Sharding vs. TiDB and CockroachDB for `Super` (Starter)](./vitess-24-mysql-sharding-vs-tidb-and-cockroachdb-for-super-starter.md)
  - [TiDB `8.5` LTS and TiKV vs. CockroachDB and YugabyteDB for `Fleet` (Starter)](./tidb-85-lts-and-tikv-vs-cockroachdb-and-yugabyte-for-fleet-starter.md)
  - [Zanzibar ReBAC Late-2026 Field Comparison: SpiceDB `v1.57.1`, OpenFGA `v1.22.1`, Permify `v1.7.6`, Ory Keto `v26.2.0`, and Postgres FDW](./zanzibar-rebac-late-2026-spicedb-1571-openfga-1221-permify-176-ory-keto-2620-and-postgres-fdw-for-fleet-and-id-2026.md)
  - [SpiceDB `1.56.2` Security, Embedded Mode, Materialize GA, and Spanner/CRDB Fixes (2026)](./spicedb-1562-security-embedded-mode-materialize-ga-and-spanner-crdb-fixes-2026.md)

## Executive Summary

**pgEdge** and its open-source **Spock** extension (`pgEdge/spock`, **PostgreSQL License**) implement **asynchronous, active-active multi-master logical replication** across standard PostgreSQL (`15`–`18`) nodes — targeting low-latency geo-distributed reads and writes without replacing PostgreSQL's storage engine with a Raft/Paxos KV layer like CockroachDB, Google Spanner, or YugabyteDB ([`pgEdge/spock` GitHub](https://github.com/pgEdge/spock); [pgEdge Distributed Postgres](https://www.pgedge.com/solutions/what-is-distributed-postgres)).

Two major 2026 milestones make pgEdge/Spock directly relevant to `Fleet` and `Super`:

1. **Spock `6.0` (Jul 16, 2026)**: Aligns conflict classification with **PostgreSQL 18** native conflict naming (`INSERT_EXISTS`, `UPDATE_MISSING`, `DELETE_EXISTS`, `DELETE_MISSING`), registers a custom PG18 `pgstat` statistics kind (`spock.get_subscription_stats()`), introduces **zero-downtime rolling upgrades (`5.x` -> `6.0`)** via multi-protocol negotiation (v5/v4), adds automatic `spock.resolutions` retention (`100` days default) and three-LSN lag tracking (`spock.lag_tracker`), and hardens **ZODAN** (Zero Downtime Add Node) with sub-second apply-worker pauses to fix a `resume_lsn` race condition ([Spock `6`: The Only Logical Choice, Jul 16, 2026](https://www.pgedge.com/blog/spock-6-the-only-logical-choice)).
2. **pgEdge ColdFront `1.0` (GA Dec 8, 2026)**: Extends Spock clusters with a writable, searchable **Apache Iceberg** cold tier accessible from every node in the cluster ([pgEdge ColdFront `1.0` Release, Dec 8, 2026](https://www.pgedge.com/press-releases/pgedge-coldfront-1-0-keeps-postgres-data-writable-and-searchable-in-open-iceberg-format-uniting-ai-analytical-and-transactional-workloads)).
3. **Critical architectural boundary (Verified)**: Despite vendor messaging emphasizing "100% standard PostgreSQL" with no fork, Spock **requires applying minimal `.diff` patches to PostgreSQL core** (`spock/patches/18/*.diff`) for conflict-avoidance hooks and `delta_apply` — meaning you must deploy pgEdge's patched Postgres images/packages (which integrate with **CloudNativePG** via a pgEdge Helm chart) rather than dropping Spock into an unpatched upstream Postgres binary ([`pgEdge/spock` GitHub](https://github.com/pgEdge/spock); [pgEdge FAQ](https://www.pgedge.com/resources/faq)).

## 1. Architecture: Logical Decoding, Conflict Resolution & Companion Extensions

Unlike physical block-level streaming replication (single primary) or Raft-replicated NewSQL engines (CockroachDB, YugabyteDB, Spanner), Spock builds active-active multi-master replication on **PostgreSQL logical decoding**:

1. **Bidirectional Provider/Subscriber Mesh**: Every node acts simultaneously as both provider and subscriber (`spock.node_create`, `spock.sub_create`), replicating selected tables/partitions/value ranges in replication sets (supporting regional data residency; [pgEdge/spock](https://github.com/pgEdge/spock); [pgEdge Distributed Postgres](https://www.pgedge.com/solutions/what-is-distributed-postgres)).
2. **Logical Clock & Last-Update-Wins (LWW) Resolution**: Each node maintains a monotonically increasing logical clock to establish a deterministic ordering across nodes even when lagged writes arrive out of order; `UPDATE-UPDATE` and `INSERT-INSERT` collisions resolve via latest commit timestamp (converting colliding inserts into full-row updates) and log to `spock.resolutions` ([7 Migration Design Considerations, Apr 14, 2025](https://www.pgedge.com/blog/unlocking-the-power-of-multi-master-7-migration-design-considerations)).
3. **`delta_apply` Commutative Numeric Columns**: For balances, counters, and inventory fields where LWW overwrites would lose concurrent updates, Spock's patched Postgres hooks allow logging the old value and applying the numeric delta:
   ```sql
   ALTER TABLE accounts ALTER COLUMN balance
     SET (log_old_value=true, delta_apply_function=spock.delta_apply);
   ```
   Concurrent `-30` and `+50` updates against `$100` converge to `$120` regardless of arrival order ([pgEdge Multi-Master Design](https://www.pgedge.com/blog/unlocking-the-power-of-multi-master-7-migration-design-considerations)).
4. **Companion Extensions & AutoDDL**:
   - **`LOLOR`** (Large Object Logical Replication): Replicates PostgreSQL large objects, which stock logical replication omits ([pgEdge HA Blog, Oct 31, 2025](https://www.pgedge.com/blog/meeting-high-availability-requirements-in-non-distributed-postgresql-deployments)).
   - **`Snowflake Sequences`**: Generates globally unique, non-colliding 64-bit IDs across concurrent writer nodes.
   - **`AutoDDL`**: Propagates schema changes automatically when `spock.enable_ddl_replication=on` and `spock.include_ddl_repset=on` are enabled ([`pgEdge/spock`](https://github.com/pgEdge/spock)).
   - **Kubernetes / CloudNativePG**: pgEdge ships a Helm chart built on the CNCF Sandbox **CloudNativePG** operator for declarative single- and multi-region clusters ([pgEdge FAQ](https://www.pgedge.com/resources/faq)).

## 2. Design Trade-offs, Failure Modes & Evidence Boundaries

| Dimension                                 | Verified Behavior / Engineering Reality                                                                                                                                                                                                                                                                                | Vendor Claim vs. Production Caveat                                                                                                                                                                                                                                                  |
| ----------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Consistency Model**                     | **Asynchronous eventual consistency** with monotonic logical-clock LWW + `delta_apply` numeric deltas. Writes commit locally with zero cross-region RTT.                                                                                                                                                               | Cannot enforce global strict serializability or cross-row uniqueness constraints under simultaneous regional writes (unlike Spanner/CockroachDB/YugabyteDB Raft). Financial ledgers or strict inventory bounds require either single-writer regional sharding or Raft-based NewSQL. |
| **Patched Postgres Core**                 | Building Spock from source requires applying `spock/patches/<pg_ver>/*.diff` to PostgreSQL core before compiling ([`pgEdge/spock`](https://github.com/pgEdge/spock)).                                                                                                                                                  | _Vendor phrasing_: "We don't fork Postgres." Technically true that patches are minimal, PostgreSQL-licensed, and submitted upstream, but operationally you are coupled to pgEdge's patched Postgres release cadence until hooks merge into core PostgreSQL.                         |
| **Cluster Topology Ceiling**              | Full-mesh multi-master subscriptions scale quadratically ($O(N^2)$).                                                                                                                                                                                                                                                   | pgEdge's own [FAQ](https://www.pgedge.com/resources/faq) states that **hierarchical replication for higher node counts is not currently supported for production usage** — keep Spock meshes compact (2–6 regional hubs).                                                           |
| **WAL Slot Bloat & Schema Symmetry**      | Unused or stalled logical replication slots retain WAL indefinitely unless bounded (`max_slot_wal_keep_size`; [Control Plane, Dec 29, 2026](https://controlplane.com/blog/post/replicate-database-across-cloud-providers-failover)). All nodes require identical table names, schemas, column types, and primary keys. | A long regional partition can exhaust primary disk if WAL retention is uncapped; operational runbooks must alert on `spock.lag_tracker` and slot disk usage.                                                                                                                        |
| **Conflict Table Bloat (Fixed in `6.0`)** | Pre-`6.0` `spock.resolutions` grew unboundedly on busy multi-master clusters; Spock `6.0` adds indexed `log_time`, `spock.resolutions_retention_days` (default `100`), and `spock.cleanup_resolutions()` ([Spock `6` Blog](https://www.pgedge.com/blog/spock-6-the-only-logical-choice)).                              | Pin **Spock `6.0+`** on PostgreSQL `18` to gain native `pgstat` conflict counters, rolling upgrades, ZODAN `resume_lsn` safety, and automated resolution cleanup.                                                                                                                   |

## 3. Comparison: pgEdge/Spock `6.0` vs. CockroachDB, YugabyteDB, Google Spanner & Turso

| Database                 | Consistency & Write Path                              | Postgres Compatibility                               | Geo-Write Latency                                  | License & Self-Hosting                      | Best Fit in `developing-today/code`                                                                                                         |
| ------------------------ | ----------------------------------------------------- | ---------------------------------------------------- | -------------------------------------------------- | ------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------- |
| **pgEdge / Spock `6.0`** | **Async active-active** (LWW + `delta_apply`)         | **100% PG `18` + extensions** (minimal core patches) | **Local RTT** (no cross-region consensus)          | **PostgreSQL License** (CloudNativePG Helm) | Multi-region read/write Postgres where local latency & full PG extension ecosystem (`pgvector`, FDW, triggers) trump global serializability |
| **CockroachDB `26.4`**   | **Serializable** (Raft consensus per range)           | Wire-compatible subset (no PG C extensions)          | Cross-region Raft quorum RTT                       | BSL (commercial/enterprise license)         | Global strongly-consistent OLTP (`Fleet` billing/control plane)                                                                             |
| **YugabyteDB `2026.1`**  | **Serializable/SI** (Raft DocDB; async `xCluster` DR) | PG query layer (partial extension support)           | Cross-region Raft (or local with async `xCluster`) | Apache-2.0 core                             | Self-hosted distributed SQL when PG query semantics + Raft durability are needed                                                            |
| **Google Spanner**       | **External consistency** (TrueTime + Paxos)           | PG dialect interface (subset)                        | Managed GCP multi-region                           | Proprietary GCP SaaS                        | Managed GCP-native global state / Zanzibar ReBAC                                                                                            |
| **Turso / libSQL**       | Embedded SQLite + async CDC sync (Last-Push-Wins)     | SQLite dialect                                       | Local embedded SQLite (0 ms)                       | MIT / OSS                                   | Edge/mobile/per-tenant `id` & `Launchpad` databases                                                                                         |

## 4. Cross-Platform, Wasm & Edge Implications

- **Cloudflare Workers & Edge (`Launchpad`)**: pgEdge explicitly targets pairing regional Spock Postgres hubs with edge runtimes (Cloudflare Workers via Hyperdrive) so each geographic edge zone writes to a nearby Postgres node without global write-forwarding latency ([pgEdge Distributed Postgres](https://www.pgedge.com/solutions/what-is-distributed-postgres)).
- **Wasm & Android (`id`)**: Spock is a server-side C PostgreSQL extension (Linux/containers) and does not run in Wasm or on Android; mobile/local-first clients remain better served by **Turso/SQLite**, **Automerge**, or **Willow**.

## 5. Concrete Relevance to `Fleet`, `Super`, and Homelab

1. **Use CloudNativePG + Spock `6.0` (PG `18`) Only When Multi-Region Local-Write Latency Outweighs Strict Serializability**: For regionalized `Super`/`Fleet` workloads (e.g., tenant-sharded metadata, regional catalogs, or `pgvector` AI workloads) that need full PostgreSQL extensions + zero-egress regional reads/writes, Spock `6.0` on CloudNativePG avoids CockroachDB's BSL license and extension gaps.
2. **Keep Global Strongly-Consistent Invariants Off Async Multi-Master**: Do **not** put SpiceDB datastores, unique global username/handle registries, or strict double-spend financial ledgers on async LWW Spock without single-writer regional partitioning or Raft consensus (CockroachDB/YugabyteDB/Spanner).
3. **Evaluate pgEdge ColdFront `1.0` Alongside DuckLake / R2 Iceberg**: ColdFront `1.0`'s writable Iceberg cold tier over Spock clusters is worth benchmarking against `DuckLake 1.1` on Cloudflare R2 for `Fleet` and `Atlas` historical analytics.

## 6. Follow-Up Research & Newly Queued Candidates

- **`Flatcar Container Linux` & `Kairos`** (immutable Kubernetes OS alternatives to Talos Linux)
- **`Fjall`** (pure-Rust LSM-tree embedded KV engine vs. RocksDB/redb/SlateDB)
- **PostgreSQL `18` Native Logical Replication Conflict Detection** (`pgstat` conflict counters and upstreaming status of Spock's hooks)
- **pgEdge `ColdFront 1.0` vs. `pg_mooncake` / `pg_duckdb` / `DuckLake 1.1`** (writable Apache Iceberg tables inside PostgreSQL)
- **DeepSeek `3FS`** (NVMe + RDMA parallel AI filesystem vs. JuiceFS)

## References

1. [GitHub — `pgEdge/spock` (PostgreSQL License, Core Patches `spock/patches/18/*.diff`, AutoDDL & Node/Subscription Setup)](https://github.com/pgEdge/spock)
2. [pgEdge Blog — _Spock 6: The Only Logical Choice_ (Jul 16, 2026; PG18 Conflict Classification, `pgstat` Counters, Rolling Upgrades `5.x`->`6.0`, ZODAN `resume_lsn` Fix & `resolutions_retention_days`)](https://www.pgedge.com/blog/spock-6-the-only-logical-choice)
3. [pgEdge Press Release — _pgEdge ColdFront `1.0` Keeps Postgres Data Writable and Searchable in Open Iceberg Format_ (Dec 8, 2026)](https://www.pgedge.com/press-releases/pgedge-coldfront-1-0-keeps-postgres-data-writable-and-searchable-in-open-iceberg-format-uniting-ai-analytical-and-transactional-workloads)
4. [pgEdge FAQ — _Postgres Questions Answered_ (PostgreSQL License, Core Patches, Hierarchical Replication Caveat & CloudNativePG Helm Chart)](https://www.pgedge.com/resources/faq)
5. [pgEdge Blog — _Unlocking the Power of Multi-Master: 7 Migration Design Considerations_ (Apr 14, 2025; Logical Clock, LWW & `spock.delta_apply`)](https://www.pgedge.com/blog/unlocking-the-power-of-multi-master-7-migration-design-considerations)
6. [pgEdge Blog — _Meeting High Availability Requirements in Non-Distributed PostgreSQL Deployments_ (Oct 31, 2025; `LOLOR`, `Snowflake Sequences` & Schema Symmetry)](https://www.pgedge.com/blog/meeting-high-availability-requirements-in-non-distributed-postgresql-deployments)
7. [pgEdge — _Distributed Postgres: Multi-Master & Active-Active_ (PG 16–18 & Edge Platform Integration)](https://www.pgedge.com/solutions/what-is-distributed-postgres)
8. [pgEdge Docs — _Installing and Configuring Spock (`v5`)_](https://docs.pgedge.com/spock-v5/development/install_spock/)
9. [Control Plane Blog — _Database Replication Across Cloud Providers_ (Dec 29, 2026; Logical Replication Slot WAL Retention & YugabyteDB `xCluster` Async Caveats)](https://controlplane.com/blog/post/replicate-database-across-cloud-providers-failover)
