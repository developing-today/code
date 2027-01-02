# PostgreSQL 19.0 Logical Replication (`retain_dead_tuples`, `max_retention_duration`, Sequence Sync, `EXCEPT TABLE` & Dynamic `effective_wal_level`) vs. `pgEdge / Spock` for Fleet & Super (2026)

- **Category**: Databases, AuthZ & Infra — Distributed Postgres, Logical Replication & Conflict Semantics
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra
- **Primary Targets**: [PostgreSQL 19.0 Release Notes](https://www.postgresql.org/docs/current/release-19.html), [PostgreSQL 19 Logical Replication Conflicts (`29.8`)](https://www.postgresql.org/docs/current/logical-replication-conflicts.html), [`pg_subscription` Catalog (`52.54`)](https://www.postgresql.org/docs/current/catalog-pg-subscription.html), [`pgEdge` Core Extensions (PostgreSQL License)](https://github.com/pgedge)
- **Related Catalog Articles**:
  - [PostgreSQL 18 to 19 Overview (Async I/O, `REPACK CONCURRENTLY`, `WAIT`, `pg_plan_advice`, OAuth 2.0)](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)
  - [pgEdge & Spock 6.0 Active-Active Multi-Master Postgres](./pgedge-and-spock-60-2025-2026-multi-master-active-active-postgres-18-delta-apply-zodan-coldfront-iceberg-and-vs-cockroachdb-yugabytedb-spanner-for-fleet-and-super-2026.md)
  - [Citus 13–15.0 (PG17–PG19) Sharded Postgres](./citus-13-to-150-2025-2026-pg17-pg19-mx-safe-restore-points-sorted-merge-repack-security-hardening-and-vs-cockroachdb-spanner-multigres-for-fleet-and-super-2026.md)
  - [Multigres 0.1, OrioleDB & PgDog Postgres Sharding](./multigres-01-orioledb-and-pgdog-2026-vitess-style-postgres-sharding-undo-mvcc-vs-cockroachdb-and-spanner-for-fleet-and-super-2026.md)
  - [ElectricSQL v1.0–v1.5 Postgres Shapes](./electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md)
  - [Rocicorp Zero v1.0 Server-Authoritative Postgres Sync](./rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md)
  - [CockroachDB v26.2.15 LTS & v26.4 Post-Quantum Hardening](./cockroachdb-v26215-lts-and-v264-dec-2026-post-quantum-x25519mlkem768-pqc-only-ecdsa-p384-aes256-jwk-fix-viewactivityredacted-and-arm64-minlz-hardening-for-fleet-and-super-2026.md)
  - [Google Cloud Spanner Late-2026 Updates](./gcp-spanner-late-2026-default-isolation-parameterized-views-queues-and-direct-connectivity-2026.md)
- **Program Refs**: `Refs #20785`
- **Last Researched**: 2027-01-01

---

## 1. Executive Summary

Released on **November 19, 2026**, **PostgreSQL 19.0** delivers the largest native logical-replication upgrade since PostgreSQL 10 ([PostgreSQL 19.0 Release Notes](https://www.postgresql.org/docs/current/release-19.html), [pgEdge PG19 Overview](https://www.pgedge.com/blog/postgresql-19-is-here-worth-the-wait)). Five capabilities directly reshape zero-downtime upgrades, CDC fan-out, and multi-node Postgres topologies:

1. **Bounded Dead-Tuple Conflict Detection (`retain_dead_tuples` + `max_retention_duration`)**: Subscriptions can retain dead tuples, commit timestamps, and replication origins via an internal `pg_conflict_detection` slot so concurrent delete-vs-update races (`update_deleted`) are accurately distinguished from `update_missing`, with an automatic retention circuit breaker (`pg_subscription.subretentionactive`) to prevent runaway vacuum bloat ([`29.8. Conflicts`](https://www.postgresql.org/docs/current/logical-replication-conflicts.html), [`52.54. pg_subscription`](https://www.postgresql.org/docs/current/catalog-pg-subscription.html)).
2. **Native Sequence Synchronization (`ALL SEQUENCES` / `REFRESH SEQUENCES`)**: Closes the decade-old cutover collision trap where logical subscribers replicated rows but left `SERIAL`/`IDENTITY` counters behind ([`release/19.0/`](https://www.postgresql.org/docs/release/19.0/)).
3. **Zero-Restart Dynamic WAL Level (`effective_wal_level`)**: Publishers running `wal_level = replica` automatically promote `effective_wal_level` to `logical` when the first logical slot is created and revert to `replica` when the last logical slot is dropped ([Neon PG19 Guide](https://neon.com/postgresql/postgresql-19/logical-replication-improvements)).
4. **Publication Exclusions (`FOR ALL TABLES EXCEPT TABLE`)**: Eliminates brittle explicit table allowlists when skipping staging, scratch, or audit tables ([`release/19.0/`](https://www.postgresql.org/docs/release/19.0/)).
5. **Credential Hygiene & Parallel SQL-Level Replication**: `CREATE SUBSCRIPTION ... SERVER` consumes `postgres_fdw` foreign servers instead of plaintext `subconninfo`, `wal_receiver_timeout` becomes per-subscription/user, and `pg_replication_origin_session_setup()` adds an optional `pid` parameter (`commit 5b148706`) for parallel replication workers ([`release-19.html`](https://www.postgresql.org/docs/current/release-19.html), [pgPedia PG19](https://pgpedia.info/postgresql-versions/postgresql-19.html)).

Critically, however, **native PostgreSQL 19 stops at conflict _detection_ and logging**—it still lacks configurable conflict _resolution_ policies (such as LWW or delta-apply), leaving full active-active multi-master workloads to PostgreSQL-licensed extensions like **`pgEdge / Spock 5–6`** or consensus-backed distributed SQL (**CockroachDB**, **Google Cloud Spanner**).

---

## 2. Architecture & Mechanism Deep Dive

### 2.1 `retain_dead_tuples`, `pg_conflict_detection` & `max_retention_duration`

In PostgreSQL 18 and earlier, if a row was concurrently deleted on a subscriber and then vacuumed away before an upstream `UPDATE` arrived, the apply worker could only report `update_missing`—making it impossible to tell whether the row never existed, was truncated, or lost a concurrent delete race.

PostgreSQL 19 solves this via subscription-level tuple retention (authored by Zhijie Hou):

- Enabling `retain_dead_tuples = true` (paired with `track_commit_timestamp = on`) maintains an internal **`pg_conflict_detection`** slot that holds back the subscriber's dead-tuple horizon so recently deleted tuples, their commit timestamps, and their replication origins remain inspectable ([`ALTER SUBSCRIPTION`](https://www.postgresql.org/docs/current/sql-altersubscription.html), [`29.8. Conflicts`](https://www.postgresql.org/docs/current/logical-replication-conflicts.html)).
- When an upstream `UPDATE` targets a tuple concurrently deleted by a **different** origin, PostgreSQL logs `conflict=update_deleted`, increments `pg_stat_subscription_stats.update_deleted`, and skips the update. (If deleted by the _same_ origin or cleared via `TRUNCATE`, it remains `update_missing`.)
- **Bloat Circuit Breaker (`max_retention_duration`)**: Because holding back dead tuples on an idle or lagging subscription can cause severe table bloat, PostgreSQL 19 adds `max_retention_duration`. The shared catalog `pg_subscription` exposes both `subretaindeadtuples` (configured intent) and `subretentionactive` (live status — automatically flips `false` once retention exceeds `max_retention_duration`, releasing dead tuples for `VACUUM` while trading away `update_deleted` detection during the outage) ([`52.54. pg_subscription`](https://www.postgresql.org/docs/current/catalog-pg-subscription.html), [`CREATE SUBSCRIPTION`](https://www.postgresql.org/docs/current/sql-createsubscription.html)).

### 2.2 Complete PG19 Native Conflict Matrix

| Conflict Type           | Trigger Condition                                                  | Requires `track_commit_timestamp`? | Requires `retain_dead_tuples`? | PG19 Default Behavior                        |
| :---------------------- | :----------------------------------------------------------------- | :--------------------------------- | :----------------------------- | :------------------------------------------- |
| `insert_exists`         | Incoming `INSERT` violates `NOT DEFERRABLE` unique constraint      | Optional (for origin/TS logging)   | No                             | **Raises error; halts apply worker**         |
| `update_exists`         | Incoming `UPDATE` violates `NOT DEFERRABLE` unique constraint      | Optional (for origin/TS logging)   | No                             | **Raises error; halts apply worker**         |
| `update_origin_differs` | Local row modified by another origin                               | Yes                                | No                             | **Applies incoming update unconditionally**  |
| `update_deleted`        | Target row concurrently deleted by another origin                  | Yes                                | **Yes**                        | **Skips incoming update** (logged & counted) |
| `update_missing`        | Target row absent (same-origin delete, truncate, or never existed) | No                                 | No                             | Skips incoming update                        |
| `delete_origin_differs` | Local row modified by another origin                               | Yes                                | No                             | **Applies incoming delete unconditionally**  |
| `delete_missing`        | Target row absent                                                  | No                                 | No                             | Skips incoming delete                        |

_Source_: [PostgreSQL 19 Documentation §29.8 Conflicts](https://www.postgresql.org/docs/current/logical-replication-conflicts.html).

### 2.3 Sequence Sync, `EXCEPT TABLE`, Dynamic WAL Level & FDW Auth

- **Sequences (`ALL SEQUENCES` / `REFRESH SEQUENCES`)**: `CREATE PUBLICATION pub FOR ALL SEQUENCES` and `ALTER SUBSCRIPTION sub REFRESH SEQUENCES` synchronize sequence values periodically and on `ADD|SET|REFRESH|DROP PUBLICATION`, with `pg_get_sequence_data()` exposing sequence sync state ([`release/19.0/`](https://www.postgresql.org/docs/release/19.0/), [UduLabs PG19](https://udulabs.com/blog/logical-replication-in-postgresql-19/)). This ensures post-failover sequence values are at least as high as the old primary, preventing primary-key collisions without manual `setval()` scripts.
- **Dynamic WAL Level**: With `wal_level = replica`, creating the first logical slot dynamically promotes `effective_wal_level` to `logical` (visible via `SHOW effective_wal_level`, `pg_controldata`, and `pg_control_checkpoint()`) without a server restart; dropping the final logical slot returns it to `replica` ([`release/19.0/`](https://www.postgresql.org/docs/release/19.0/), [Neon](https://neon.com/postgresql/postgresql-19/logical-replication-improvements)).
- **Exclusion Lists (`EXCEPT TABLE`)**: `CREATE PUBLICATION pub FOR ALL TABLES EXCEPT TABLE (scratch, audit_log)` allows future schema additions to replicate automatically while keeping high-churn transient tables out of WAL bandwidth ([Neon](https://neon.com/postgresql/postgresql-19/logical-replication-improvements)).
- **Foreign Server Credentials & Parallel Apply**: `CREATE SUBSCRIPTION ... SERVER` binds a subscription to a `postgres_fdw` foreign server (`pg_subscription.subserver`, leaving `subconninfo` `NULL`), avoiding embedded plaintext passwords in `pg_subscription`. Meanwhile, `pg_replication_origin_session_setup(node_name, pid)` enables external SQL-level replication frameworks to coordinate parallel apply workers ([`52.54. pg_subscription`](https://www.postgresql.org/docs/current/catalog-pg-subscription.html), [pgPedia PG19](https://pgpedia.info/postgresql-versions/postgresql-19.html)).

---

## 3. Native PostgreSQL 19 vs. `pgEdge / Spock 5–6` vs. Distributed SQL

In September 2025, pgEdge re-licensed its core extensions—**Spock**, **Snowflake**, and **lolor**—from proprietary terms to the **PostgreSQL License** ([github.com/pgedge](https://github.com/pgedge)). Comparing native PG19 against Spock and consensus-backed distributed SQL clarifies where each architecture belongs:

| Capability               | Native PostgreSQL 19.0                                                                          | `pgEdge / Spock 5–6` (PostgreSQL License)                               | CockroachDB / Google Spanner                      |
| :----------------------- | :---------------------------------------------------------------------------------------------- | :---------------------------------------------------------------------- | :------------------------------------------------ |
| **Conflict Detection**   | Native (`retain_dead_tuples` + `update_deleted` + origin/TS logging)                            | Native + Spock conflict log & ACE Merkle-tree diff/repair               | N/A (linearizable Raft/Paxos prevents divergence) |
| **Conflict Resolution**  | **None configurable** (`insert_exists`/`update_exists` halt; origin-differs blindly overwrites) | Configurable LWW, delta-apply counters, custom hooks                    | Serializable transactions (no post-hoc merge)     |
| **DDL Replication**      | Manual / freeze DDL during cutover                                                              | AutoDDL + concurrent index helpers (`app-concurrent-index`)             | Native transactional online DDL                   |
| **Sequence / ID Safety** | `ALL SEQUENCES` / `REFRESH SEQUENCES` (primary → standby cutover)                               | `Snowflake` distributed IDs + Spock sequences                           | `UUIDv7` / Spanner bit-reversed sequences         |
| **Zero-Restart Enable**  | Yes (`wal_level = replica` → dynamic `effective_wal_level`)                                     | Requires Spock extension preload (`shared_preload_libraries`)           | Built-in cluster replication                      |
| **Major Upgrade Trap**   | Logical upgrade carries sequences; watch `sync_table_error_count` rename                        | `pg_upgrade --link` **drops Spock replication origins** (must recreate) | Rolling node upgrades                             |

_Sources_: [`release-19.html`](https://www.postgresql.org/docs/current/release-19.html), [pgEdge PG19 Blog](https://www.pgedge.com/blog/postgresql-19-is-here-worth-the-wait), [pgEdge Release Notes](https://docs.pgedge.com/platform/pgedge_rel_notes/), [Aiven PG19 Migration Guide](https://aiven.io/blog/move-the-elephant-keep-the-lights-on).

---

## 4. Operational Failure Modes & Upgrade Pitfalls (Verified 2026)

1. **Monitoring Breakage (`sync_error_count` → `sync_table_error_count`)**: PostgreSQL 19 renames `pg_stat_subscription_stats.sync_error_count` to `sync_table_error_count` ([pgEdge](https://www.pgedge.com/blog/postgresql-19-is-here-worth-the-wait), [Upgrading to PG19](https://iaziz786.com/blog/upgrading-to-postgresql-19/)). Prometheus `postgres_exporter` dashboards and alert rules querying the old column will fail immediately after upgrade.
2. **Unbounded Vacuum Bloat Without `max_retention_duration`**: Enabling `retain_dead_tuples` on a subscription that goes offline or stalls holds back `VACUUM` across the subscriber until `max_retention_duration` trips `subretentionactive = false`. Always pair `retain_dead_tuples = true` with an explicit `max_retention_duration` ceiling and alert when `subretentionactive` transitions to `false` ([`CREATE SUBSCRIPTION`](https://www.postgresql.org/docs/current/sql-createsubscription.html), [`52.54. pg_subscription`](https://www.postgresql.org/docs/current/catalog-pg-subscription.html)).
3. **Silent Overwrite on `update_origin_differs` / `delete_origin_differs`**: Because PG19 applies incoming updates/deletes unconditionally even when the local row was modified by another origin, running two-way native logical replication without an application-level partitioning key or Spock/CRDT layer will silently clobber concurrent writes ([`29.8. Conflicts`](https://www.postgresql.org/docs/current/logical-replication-conflicts.html)).
4. **Spock `pg_upgrade --link` Origin Loss**: As documented by pgEdge on November 19, 2026, in-place major upgrades via `pg_upgrade --link` do not carry over Spock's replication origins; operators must recreate origins or use a rolling new-node upgrade ([pgEdge](https://www.pgedge.com/blog/postgresql-19-is-here-worth-the-wait)).
5. **Default Changes Affecting Replicated Clusters**: PG19 disables JIT by default (`jit = off`), raises `max_locks_per_transaction` to `128`, enables `log_lock_waits` by default, switches default TOAST compression from `pglz` to `lz4`, and moves the wraparound warning threshold from 40M to 100M transactions ([`release-19.html`](https://www.postgresql.org/docs/current/release-19.html), [pgEdge](https://www.pgedge.com/blog/postgresql-19-is-here-worth-the-wait)).

---

## 5. Cross-Platform, Wasm & Edge/Sync Implications

- **Zero-Restart CDC for Local-First Sync Engines (`Zero`, `ElectricSQL`, `PowerSync`)**: Dynamic `effective_wal_level` removes the biggest onboarding friction for syncing Postgres with browser/Wasm/Android clients (via [Rocicorp Zero](./rocicorp-zero-v10-june-2026-zql-zero-cache-server-authoritative-mutators-and-postgres-sync-vs-electricsql-powersync-2026.md) or [ElectricSQL](./electricsql-v10-to-v15-2025-2026-postgres-shapes-chunked-log-sqli-fix-and-databricks-cloud-shutdown-2026.md)): managed or self-hosted PG19 primaries running `wal_level = replica` can attach CDC sync workers on demand with zero restart.
- **No Native Multi-Writer Edge Merge**: Because PG19 logical replication neither resolves `insert_exists`/`update_exists` nor preserves causal LWW/CRDT state natively, offline-first Android/Wasm clients (`id`, Launchpad) should continue using server-authoritative mutators (Zero) or CRDT/prolly-tree layers rather than bidirectional raw Postgres logical replication.

---

## 6. Concrete Relevance to Our Projects (Fleet, Super, Launchpad, `id`)

- **Fleet & Homelab Zero-Downtime Upgrades**: Standardize on PG19 `wal_level = replica` (relying on dynamic `effective_wal_level`), `FOR ALL TABLES EXCEPT TABLE (...)` (excluding transient job/telemetry tables), and `FOR ALL SEQUENCES` / `REFRESH SEQUENCES` for CloudNativePG/Talos major upgrades and read-replica migrations.
- **Hardened Subscription Templates**: Mandate `CREATE SUBSCRIPTION ... SERVER` (via `postgres_fdw` foreign servers) instead of plaintext `CONNECTION` strings in Fleet SQL migrations, set explicit `max_retention_duration` whenever `retain_dead_tuples = true` is enabled, and update monitoring queries for `sync_table_error_count` + `update_deleted` + `subretentionactive`.
- **Architecture Boundary for Super & Fleet**: Use **native PG19 logical replication** strictly for unidirectional CDC, blue/green upgrades, and read fan-out; use **`pgEdge / Spock`** (now PostgreSQL-licensed) only when geo-distributed active-active Postgres with LWW/delta-apply is explicitly required; and use **Google Cloud Spanner / CockroachDB** when strict serializable multi-region writes are mandatory.

---

## 7. Fact / Claim / Speculation Separation

- **Verified Facts**: PostgreSQL 19.0 GA release date (November 19, 2026), `retain_dead_tuples` + `max_retention_duration` + `pg_conflict_detection` slot, `pg_subscription.subretaindeadtuples` / `subretentionactive` / `subserver`, `pg_stat_subscription_stats.update_deleted` and `sync_error_count` → `sync_table_error_count` rename, `ALL SEQUENCES` / `REFRESH SEQUENCES`, `EXCEPT TABLE`, dynamic `effective_wal_level`, `pg_replication_origin_session_setup(pid)` (`commit 5b148706`), and pgEdge's September 2025 re-licensing of Spock/Snowflake/lolor to the PostgreSQL License ([`release-19.html`](https://www.postgresql.org/docs/current/release-19.html), [`29.8. Conflicts`](https://www.postgresql.org/docs/current/logical-replication-conflicts.html), [`52.54. pg_subscription`](https://www.postgresql.org/docs/current/catalog-pg-subscription.html), [github.com/pgedge](https://github.com/pgedge)).
- **Vendor / Author Benchmarks**: Neon's estimate that direct `COPY TO` on partitioned tables is ~7–8% faster than a subquery ([Neon](https://neon.com/postgresql/postgresql-19/logical-replication-improvements)); pgEdge's single-node `REPACK CONCURRENTLY` test sustaining ~2,000 inserts/sec without failed transactions ([pgEdge](https://www.pgedge.com/blog/postgresql-19-is-here-worth-the-wait)).
- **Architectural Recommendation**: Adopting PG19 `SERVER`-backed subscriptions, `max_retention_duration` circuit breakers, and strict separation between unidirectional native logical replication vs. Spock/Spanner for Fleet and Super.

---

## 8. Primary Citations & Links

1. [PostgreSQL 19.0 Official Release Notes (`release-19.html`)](https://www.postgresql.org/docs/current/release-19.html)
2. [PostgreSQL 19.0 Release Notes Archive (`docs/release/19.0/`)](https://www.postgresql.org/docs/release/19.0/)
3. [PostgreSQL 19 Documentation — §29.8 Logical Replication Conflicts](https://www.postgresql.org/docs/current/logical-replication-conflicts.html)
4. [PostgreSQL 19 Documentation — §52.54 `pg_subscription` System Catalog](https://www.postgresql.org/docs/current/catalog-pg-subscription.html)
5. [PostgreSQL 19 Documentation — `CREATE SUBSCRIPTION`](https://www.postgresql.org/docs/current/sql-createsubscription.html)
6. [PostgreSQL 19 Documentation — `ALTER SUBSCRIPTION`](https://www.postgresql.org/docs/current/sql-altersubscription.html)
7. [pgEdge Blog — PostgreSQL 19 is Here: Worth the Wait (Nov 19, 2026)](https://www.pgedge.com/blog/postgresql-19-is-here-worth-the-wait)
8. [pgEdge GitHub Organization — PostgreSQL License Re-Licensing of Spock, Snowflake & lolor](https://github.com/pgedge)
9. [Neon — PostgreSQL 19 Logical Replication Improvements (Dec 22, 2026)](https://neon.com/postgresql/postgresql-19/logical-replication-improvements)
10. [Aiven — Move the Elephant, Keep the Lights On (PG19 Logical Migration Guide, Oct 2026)](https://aiven.io/blog/move-the-elephant-keep-the-lights-on)
11. [pgPedia — PostgreSQL 19 Function & Commit Reference](https://pgpedia.info/postgresql-versions/postgresql-19.html)
12. [Upgrading to PostgreSQL 19 — Breaking Changes Checklist (Nov 21, 2026)](https://iaziz786.com/blog/upgrading-to-postgresql-19/)
