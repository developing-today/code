# PostgreSQL `pg_createsubscriber` (PG18 → PG18.6 → PG19): Zero-Copy Physical-to-Logical Standby Conversion, `pg_createsubscriber.conf` Isolation, `--logdir`, `--all`/`--clean`/`--enable-two-phase`, & Operational Guardrails for Fleet & Super

- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`#20785`)
- **Primary Upstreams**: [PostgreSQL 19 `pg_createsubscriber` Docs](https://www.postgresql.org/docs/current/app-pgcreatesubscriber.html), [PostgreSQL 19 Release Notes](https://www.postgresql.org/docs/current/release-19.html) (Nov 19, 2026), [PostgreSQL 18.6 Release Notes](https://www.postgresql.org/docs/18/release-18-6.html) (Aug 13, 2026), & [PostgreSQL 18 Release Notes](https://www.postgresql.org/docs/18/release-18.html) (Sep 25, 2025)
- **Status**: Living research note (producer-complete, statically audited).

---

## 1. Executive Summary

`pg_createsubscriber` converts an **existing stopped physical standby** into a **logical replica** without performing a logical initial table copy (`COPY` phase)—making large-database migrations, blue/green major-version upgrades, and read/write fork workflows dramatically faster and lighter on I/O. Across **PostgreSQL 18**, **18.6**, and **19**, the utility matured from a sharp low-level primitive into an automation-safe runbook tool:

1. **PostgreSQL 18 (Sep 2025)**: Added **`--all`** (cover every connectable non-template database), **`--enable-two-phase`** (activate 2PC on created subscriptions up front), and **`--clean=publications`** (remove stale replicated publications on the subscriber; originally proposed as `-R`/`--remove`).
2. **PostgreSQL 18.6 (Aug 2026)**: Fixed a critical leak where failed conversions left orphaned publications and replication slots behind on the source primary.
3. **PostgreSQL 19 (Nov 2026)**: Isolated temporary recovery settings into **`pg_createsubscriber.conf`** (included from `postgresql.auto.conf` via `include_if_exists` and renamed to **`pg_createsubscriber.conf.disabled`** upon success) rather than mutating `postgresql.auto.conf` directly, and added **`-l` / `--logdir=directory`** for timestamped per-run conversion logs.

---

## 2. How `pg_createsubscriber` Works (Step-by-Step)

Per the [PostgreSQL 19 documentation](https://www.postgresql.org/docs/current/app-pgcreatesubscriber.html) and [Fastware technical walkthrough](https://www.postgresql.fastware.com/blog/an-introduction-to-postgresql-pg-createsubscriber), the command **must run on the target (standby) server** while stopped:

1. **Prerequisite Verification**: Confirms the target server is stopped, then temporarily starts it using `pg_ctl` to validate GUCs on both nodes:
   - _Source (Primary)_: `wal_level`, `max_wal_senders`, `max_replication_slots`.
   - _Target (Standby)_: `max_worker_processes`, `max_logical_replication_workers`, `max_active_replication_origins`.
2. **Publication & Replication Slot Creation on Source**: For each database, creates a `FOR ALL TABLES` publication and replication slot (default name pattern: `pg_createsubscriber_%u_%x` using database OID and a random integer). The LSN of the final created slot becomes **`consistent_lsn`**, guaranteeing zero lost transactions.
3. **Isolated Recovery to `consistent_lsn` & Promotion (PG19)**: Writes `recovery_target_lsn`, `recovery_target_timeline`, `recovery_target_inclusive`, and `recovery_target_action = promote` into **`pg_createsubscriber.conf`**, referenced by `include_if_exists` inside `postgresql.auto.conf`, then restarts the target. Respects `--recovery-timeout`. Once read-write promotion completes, renames the file to **`pg_createsubscriber.conf.disabled`**.
4. **Disabled Subscription Creation & Origin Advance**: On each target database, creates a subscription bound to the source slot with `copy_data = false` and `enabled = false`, advances its replication origin directly to `consistent_lsn`, and then enables logical replication.
5. **Publication Hygiene**: Drops publications replicated from the primary prior to the recovery cutoff (they serve no purpose on the new subscriber).

---

## 3. Version Evolution Matrix (`PG18` → `PG18.6` → `PG19`)

| Release       | Date         | Key `pg_createsubscriber` Additions & Fixes                                                                                                                                                                                                                                                                           |
| :------------ | :----------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`PG 18.0`** | Sep 25, 2025 | Added **`--all`** (all connectable non-template DBs), **`--enable-two-phase`**, and **`--clean=publications`** ([Release 18](https://www.postgresql.org/docs/18/release-18.html), [Postgres Pro](https://postgrespro.com/blog/pgsql/5972351), [pgPedia](https://pgpedia.info/postgresql-versions/postgresql-18.html)) |
| **`PG 18.6`** | Aug 13, 2026 | Failure cleanup fix: removes source-side publications & replication slots created before an abort ([Release 18.6](https://www.postgresql.org/docs/18/release-18-6.html))                                                                                                                                              |
| **`PG 19.0`** | Nov 19, 2026 | Temporary recovery parameters moved into optional **`pg_createsubscriber.conf`** (`include_if_exists` → `.disabled` on success); added **`-l` / `--logdir`** timestamped log directories ([Release 19](https://www.postgresql.org/docs/current/release-19.html))                                                      |

---

## 4. Failure Modes & Operational Hazards

1. **Irrecoverable Target After Promotion**: As the PG19 documentation explicitly warns, if `pg_createsubscriber` fails _after_ the target server has been promoted, the target data directory is generally **not recoverable** back into a physical standby—provision a fresh standby from backup instead.
2. **Orphaned Slots on Pre-`18.6` Failures**: Before `18.6`, aborted runs could leave active logical replication slots pinning WAL on the primary until disk exhaustion (mitigate with PG18's `idle_replication_slot_timeout` and running `>= 18.6` / `19`).
3. **Config-File Separation on Declarative/Immutable Infra**: On NixOS, Kubernetes (**CloudNativePG**), or custom `postgresql.conf` layouts stored outside `PGDATA`, pass the explicit config-file path so `pg_ctl` starts the target cleanly, and ensure `postgresql.auto.conf` remains writable during conversion.
4. **Source Load & `FOR ALL TABLES` Scope**: Default publications cover all tables in each database—confirm replica identity (`PRIMARY KEY` or `FULL`) on tables undergoing `UPDATE`/`DELETE` before promoting a subscriber.

---

## 5. Sibling Research Links

- **PostgreSQL 18 → 19 Core Platform**: [`postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md`](./postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)
- **PostgreSQL 19 Logical Replication**: [`postgresql-19-logical-replication-retain-dead-tuples-conflict-detection-sequence-sync-except-table-dynamic-wal-level-and-vs-pgedge-spock-for-fleet-and-super-2026.md`](./postgresql-19-logical-replication-retain-dead-tuples-conflict-detection-sequence-sync-except-table-dynamic-wal-level-and-vs-pgedge-spock-for-fleet-and-super-2026.md)
- **CloudNativePG on Talos/LINSTOR**: [`cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md`](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
- **Active-Active Multi-Master Context (`pgEdge` / `Spock`)**: [`pgedge-and-spock-60-2025-2026-multi-master-active-active-postgres-18-delta-apply-zodan-coldfront-iceberg-and-vs-cockroachdb-yugabytedb-spanner-for-fleet-and-super-2026.md`](./pgedge-and-spock-60-2025-2026-multi-master-active-active-postgres-18-delta-apply-zodan-coldfront-iceberg-and-vs-cockroachdb-yugabytedb-spanner-for-fleet-and-super-2026.md)

---

## 6. Actionable Lessons for Fleet & Super

1. **Use PG19 `pg_createsubscriber --all --clean=publications --logdir=...` for Major Upgrades & Cluster Splits**: Avoid slow logical `COPY` phases on multi-hundred-GB databases by cloning a physical standby first (e.g., via `pg_combinebackup --link` or LINSTOR snapshot), then converting it with `pg_createsubscriber` and retaining the timestamped `--logdir` bundle as the audit artifact.
2. **Enforce `idle_replication_slot_timeout` & `--recovery-timeout`**: Pair both timeouts on every automated conversion run so neither a stalled standby nor an aborted primary slot can silently exhaust WAL storage.
3. **Treat Post-Promotion Failure as Disposable**: In Kubernetes/Talos runbooks, never attempt to roll back a failed promoted target in place—re-clone from a fresh standby snapshot.

---

## 7. Primary Sources

- PostgreSQL 19 `pg_createsubscriber` Manual: <https://www.postgresql.org/docs/current/app-pgcreatesubscriber.html>
- PostgreSQL 19 Release Notes (Nov 19, 2026): <https://www.postgresql.org/docs/current/release-19.html>
- PostgreSQL 18.6 Release Notes (Aug 13, 2026): <https://www.postgresql.org/docs/18/release-18-6.html>
- PostgreSQL 18 Release Notes (Sep 25, 2025): <https://www.postgresql.org/docs/18/release-18.html>
- Fastware Walkthrough of `pg_createsubscriber`: <https://www.postgresql.fastware.com/blog/an-introduction-to-postgresql-pg-createsubscriber>
- Postgres Pro PG18 CommitFest Summary: <https://postgrespro.com/blog/pgsql/5972351>
- pgPedia PostgreSQL 18 Reference: <https://pgpedia.info/postgresql-versions/postgresql-18.html>
