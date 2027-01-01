# PostgreSQL 18–19 Operational Runbooks: `idle_replication_slot_timeout` & `pg_combinebackup --link`

- **Category:** `databases-authz-infra` (Lane 4)
- **Batch:** `research-library-lane4-b230-v1`
- **Issue Refs:** `Refs #20785`
- **Researched:** `2027-01-01`
- **Next Refresh:** `2027-04-01`
- **Relevance:** High — Fleet, Super, and CloudNativePG/Talos PostgreSQL 18–19 operations, WAL bloat defense, planned maintenance pauses, and synthetic full backup reconstruction on local NVMe/XFS/Btrfs storage.
- **Verification Status:** Producer-complete and statically audited (uncompiled doc patch; no live PostgreSQL cluster executed).

## Executive Summary

PostgreSQL 18 (released September 25, 2025) introduced `idle_replication_slot_timeout` for automatic invalidation of abandoned replication slots, and `-k` / `--link` support in `pg_combinebackup` (alongside existing `--copy`, `--clone`, and `--copy-file-range` strategies) to accelerate synthetic full backup reconstruction while minimizing disk writes. Both features carry sharp operational caveats documented in PostgreSQL 18 and 19 (released November 19, 2026):

1. **`idle_replication_slot_timeout`** is checked **only during checkpoints**, is **cluster-wide** (no per-slot exemption), treats **synced failover slots (`synced = true`) as inactive** if synchronization stops, and sets `pg_replication_slots.invalidation_reason = 'idle_timeout'` without flipping `conflicting = true`.
2. **`pg_combinebackup --link`** hard-links unchanged files directly from input backups into `-o outputdir` on the same filesystem. Starting PostgreSQL or modifying files inside the synthetic output directory **mutates the shared inode in the input backups**, silently corrupting earlier restore points unless input directories are disposable copies or the output is moved to another filesystem/host first.

## Related Catalog Articles

- [PostgreSQL 18 to 19 Platform Overview](postgresql-18-to-19-2025-2026-async-io-repack-concurrently-wait-for-lsn-pg-plan-advice-and-oauth2-for-fleet-and-super-2026.md)
- [PostgreSQL 18 to 19 `pg_createsubscriber` Workflows](postgresql-18-to-19-pg-createsubscriber-workflows-all-clean-two-phase-conf-isolation-logdir-and-186-failure-cleanup-for-fleet-and-super-2026.md)
- [PostgreSQL 19 Logical Replication Enhancements](postgresql-19-logical-replication-retain-dead-tuples-conflict-detection-sequence-sync-except-table-dynamic-wal-level-and-vs-pgedge-spock-for-fleet-and-super-2026.md)
- [Neon Pageserver vs. CloudNativePG & LINSTOR](neon-pageserver-vs-cloudnativepg-and-linstor-for-branching-postgres-on-talos-and-r2-2026.md)
- [YugabyteDB 2026.11 YSQL & Resource Governance](yugabytedb-202611-ysql-connection-manager-ga-aeon-autoscaling-resource-governance-and-amp-agentic-multitenant-postgres-for-fleet-and-super-2026.md)

## 1. `idle_replication_slot_timeout` Architecture & Operational Runbook

### Verified Behavior (PostgreSQL 18 & 19)

| Property                   | Documented Behavior                                                                                                                           |
| -------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- |
| Introduced                 | PostgreSQL 18 (`postgresql.conf` / server command line only; reloadable via `pg_reload_conf()`)                                               |
| Default / Units            | `0` (disabled); unqualified integer values are interpreted as **seconds**                                                                     |
| Evaluation Trigger         | Slot invalidation occurs **during checkpoints**, not on a background timer when the threshold elapses                                         |
| Scope                      | Cluster-wide; applies to both physical and logical replication slots (no per-slot exemption)                                                  |
| Catalog Signal             | `pg_replication_slots.invalidation_reason = 'idle_timeout'` (`wal_removed`, `rows_removed`, `wal_level_insufficient` are distinct values)     |
| Conflict Flag              | Does **not** set `conflicting = true` (per Fivetran troubleshooting docs; check `invalidation_reason`, not `conflicting`)                     |
| `inactive_since` Semantics | Records when the slot became inactive (`NULL` while actively streaming); **stops updating** after invalidation                                |
| Synced Failover Slots      | Slots with `synced = true` on a standby do not perform logical decoding and track time since slot synchronization stopped in `inactive_since` |

### Failure Modes & Gotchas

- **Silent invalidation of batch CDC consumers:** Connectors such as Fivetran or periodic ETL jobs with sync intervals longer than `idle_replication_slot_timeout` lose their slot silently between syncs. Recovery requires dropping the invalidated slot, recreating it, and running a **full historical re-sync** because pre-creation WAL is gone.
- **Planned maintenance trap:** Temporarily disabling the timeout (`ALTER SYSTEM SET idle_replication_slot_timeout = '0'; SELECT pg_reload_conf();`) protects a 5-day consumer outage, **but** re-enabling the prior threshold immediately makes _any other_ slot already idle past that threshold eligible for invalidation on the next checkpoint.
- **Confusing inactivity with low traffic:** A connected consumer receiving zero application writes is **active** (`active = true`, `inactive_since IS NULL`). Only disconnected slots (no active replication connection) accumulate idle time.
- **Interaction with `max_slot_wal_keep_size`:** Both limits are enforced at checkpoint time. A slot can still hit `wal_removed` before `idle_timeout` during heavy write bursts if `max_slot_wal_keep_size` is exceeded first.

### Pre-Change & Planned-Pause Runbook

1. **Baseline current state before mutating:**
   ```sql
   SHOW idle_replication_slot_timeout;
   SHOW max_slot_wal_keep_size;
   SELECT slot_name, slot_type, active, failover, synced,
          wal_status, inactive_since, invalidation_reason
   FROM pg_replication_slots
   ORDER BY inactive_since NULLS LAST;
   ```
2. **Set threshold with repair headroom** (example from operational guidance for a 36h worst-case outage + 12h backlog catch-up = 72h threshold, alerting at 48h):
   ```sql
   ALTER SYSTEM SET idle_replication_slot_timeout = '72h';
   SELECT pg_reload_conf();
   ```
   Persist the same value in declarative configuration management (e.g., CloudNativePG `Cluster.spec.postgresql.parameters` / NixOS config) so reconcilers do not revert `postgresql.auto.conf`.
3. **For pauses exceeding the policy:** Record an expiry ticket, set `idle_replication_slot_timeout = '0'` and reload _before_ disconnecting the consumer, audit all other inactive slots during the exception window, and after resume confirm `active = true` and `invalidation_reason IS NULL` (plus newly committed change arrival for logical subscriptions) before restoring the cluster policy.
4. **Alerting contract:** Alert on `(now() - inactive_since) > 0.66 * idle_replication_slot_timeout` routed to the owning consumer, paired with actual filesystem free-space alerts (WAL distance across slots is not additive disk usage).

## 2. `pg_combinebackup --link` Reconstruction Architecture & Runbook

### Copy Strategy Comparison (PostgreSQL 19 Reference)

| Flag                | Mechanism                  | Filesystem / OS Constraint                                               | Risk to Input Backups                                                 |
| ------------------- | -------------------------- | ------------------------------------------------------------------------ | --------------------------------------------------------------------- |
| `--copy` (default)  | Regular file copy          | Any POSIX filesystem                                                     | None (fully isolated)                                                 |
| `--clone`           | Reflink / CoW file clone   | Linux 4.5+ Btrfs / XFS (with reflink), macOS APFS; errors if unsupported | None (copy-on-write isolates changes)                                 |
| `--copy-file-range` | Kernel `copy_file_range()` | Linux and FreeBSD; may share blocks or copy via optimized path           | None                                                                  |
| `-k`, `--link`      | Hard links unchanged files | Input backups and `-o outputdir` **must share one filesystem**           | **High** — mutating output or starting Postgres mutates input backups |

### Verified Limitations & Warnings

- **Inode-sharing corruption hazard:** Upstream emits an explicit runtime warning when `-k`/`--link` is used: _"Modifying files or starting the cluster from the synthetic backup might invalidate one or more of the input backups."_ Treat input directories as disposable copies slated for deletion after `pg_combinebackup` completes, or move the synthetic output to another filesystem/machine before starting PostgreSQL.
- **No chain tracking or individual integrity validation:** `pg_combinebackup` checks that backup manifests form a legal chain (oldest full backup first, final incremental last), **not** that individual backups are uncorrupted. Run `pg_verifybackup` on inputs beforehand if integrity has not already been verified.
- **Missing manifest checksum cost:** If an input backup manifest is absent or lacks the requested checksum algorithm (default `CRC32C`), `--link`, `--clone`, and `--copy-file-range` still use their fast path **while also reading every file block-by-block** to recompute the output manifest checksum.
- **Page checksum mismatch limitation:** `pg_combinebackup` does **not** recompute page checksums. Combining a chain where earlier backups had checksums disabled and a later backup had checksums enabled can produce invalid page checksums; take a new full backup after toggling checksums with `pg_checksums` (or disable/re-enable checksums on the reconstructed directory).
- **Durability note:** Do not pass `-N` / `--no-sync` in production restore pipelines; default `fsync` (or Linux `syncfs` with documented caveats) guarantees crash consistency.

### Safe Operational Procedure

1. **Dry-run and verify link strategy first:**
   ```bash
   pg_combinebackup -d -n --link -o /pgbackups/synth_full \
     /pgbackups/base_mon /pgbackups/inc_tue
   ```
2. **Choose `--clone` over `--link` on XFS/Btrfs (Talos/LINSTOR nodes):** When the backup staging volume supports reflinks, `--clone` provides near-instant reconstruction and shared blocks **without** cross-contaminating the source backup chain. Reserve `--link` for ext4/non-reflink volumes where inputs are ephemeral staging copies.
3. **Materialize, inspect single-link files, and verify:**
   ```bash
   pg_combinebackup --link --manifest-checksums=CRC32C \
     -o /pgbackups/synth_full /pgbackups/base_mon /pgbackups/inc_tue
   # Files rewritten during combine have link count == 1; unchanged linked files have > 1
   find /pgbackups/synth_full -type f -links 1 | head -n 20
   pg_verifybackup /pgbackups/synth_full
   ```
4. **Isolate before starting:** Either move `/pgbackups/synth_full` off the staging filesystem (breaking hard links) or delete `/pgbackups/base_mon` and `/pgbackups/inc_tue` _only after_ verifying retention requirements and confirming `pg_verifybackup` passes.

## 3. Concrete Relevance to Our Projects

- **Fleet & Super (CloudNativePG on Talos Linux):** Enforce declarative `idle_replication_slot_timeout` defaults (never `0` on multi-tenant primaries unless paired with strict `max_slot_wal_keep_size` and slot-owner alerts), and surface `invalidation_reason` directly in Fleet health checks instead of relying on `conflicting`.
- **Backup Pipelines on LINSTOR/XFS vs. ext4:** Prefer `pg_combinebackup --clone` on reflink-enabled XFS/Btrfs volumes for zero-risk synthetic fulls; restrict `--link` to isolated restore sandboxes where staging copies are discarded post-restore.
- **Fact vs. Vendor/Blog Guidance:** PostgreSQL 18/19 parameter semantics, checkpoint evaluation timing, `--link`/`--clone`/`--copy-file-range` constraints, and page-checksum limitations are verified directly against official PostgreSQL documentation. The 36h/48h/72h alert ratios are illustrative operational policy examples from third-party runbook guidance, not PostgreSQL defaults.

## 4. Proposed Follow-Up Issues (Ready to File)

- **Design/Ops (`Refs #20785`):** Add Fleet alert rule and runbook panel distinguishing `pg_replication_slots.invalidation_reason` (`idle_timeout` vs. `wal_removed` vs. `rows_removed` vs. `wal_level_insufficient`) and tracking `inactive_since` without misreading `conflicting = false`.
- **Backup Verification (`Refs #20785`):** Document filesystem capability matrix (`--clone` vs. `--copy-file-range` vs. `--link`) in Fleet's backup restore scripts, blocking `--link` when input directories are retained live backups.

## 5. Primary Citations

- [PostgreSQL 19 Documentation — `pg_combinebackup`](https://www.postgresql.org/docs/current/app-pgcombinebackup.html)
- [PostgreSQL 19 Documentation — 19.6. Replication (`idle_replication_slot_timeout`)](https://www.postgresql.org/docs/current/runtime-config-replication.html)
- [PostgreSQL 19 Documentation — 53.22. `pg_replication_slots`](https://www.postgresql.org/docs/current/view-pg-replication-slots.html)
- [PostgreSQL 18 Release Notes](https://www.postgresql.org/docs/18/release-18.html)
- [pgsql-hackers — Add `-k`/`--link` option to `pg_combinebackup` (Jan 15, 2025)](https://www.postgresql.org/message-id/CAO_rXXBS0NictfmXodASjxqKgFDtUj_J1xUL100oeGJ3Mt+K8w@mail.gmail.com)
- [OneUptime — Setting `idle_replication_slot_timeout` Around Planned Pauses (Sep 21, 2026)](https://oneuptime.com/blog/post/2026-09-21-postgresql-18-idle-replication-slot-timeout-planned-pauses/view)
- [Fivetran — Replication Slot Invalidated by Idle Timeout](https://fivetran.com/docs/connectors/databases/postgresql/troubleshooting/replication-slot-invalidated-idle-timeout)
