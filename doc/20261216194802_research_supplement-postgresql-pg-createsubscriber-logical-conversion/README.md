# PostgreSQL `pg_createsubscriber`: Converting Physical Standbys to Logical Subscribers Without Initial Table Copy

- **Track / Matrix Cells**: Track H (`H349`-`H351`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b265` (`offset-producer-seat`)
- **Primary Sources**:
  - PostgreSQL Documentation: `pg_createsubscriber`: https://www.postgresql.org/docs/current/app-pgcreatesubscriber.html

## 1. Why `pg_createsubscriber` Matters for Large Databases

Bootstrapping a standard PostgreSQL logical replica with `CREATE SUBSCRIPTION` performs a logical `COPY` of every table in the publication over the network. On multi-terabyte databases, this initial copy is slow, generates heavy primary I/O and WAL bloat, and holds a long-lived logical replication slot open for hours.

`pg_createsubscriber` (introduced in PostgreSQL 17 and expanded in PostgreSQL 18/19 with `--all` and publication reuse) eliminates the logical initial copy by converting an existing **physical streaming standby** (seeded quickly via `pg_basebackup`, filesystem snapshots, or storage clones) directly into a **logical replication subscriber** with zero data loss.

## 2. Exact Conversion Protocol and LSN Synchronization

`pg_createsubscriber` must be executed on the **target (standby) host** while the target PostgreSQL server is **stopped** (it exits with an error if the target is already running):

1. **Prerequisite Verification**: Starts the target server temporarily with controlled options and checks both source (primary) and target prerequisites (e.g., `wal_level = logical` on primary, sufficient `max_replication_slots` and `max_wal_senders`).
2. **Source Publication & Logical Slot Creation**: For each target database, creates a publication (`FOR ALL TABLES` unless an existing `--publication` is specified and reused for partial replication) and a logical replication slot on the source server. Default generated names follow `pg_createsubscriber_%u_%x` (database OID + random hex).
3. **Consistent Stopping Point (`recovery_target_lsn`)**: Records the LSN of the **last created logical replication slot** on the source server. This LSN serves simultaneously as:
   - The physical recovery stopping target (`recovery_target_lsn`) for the standby, and
   - The exact logical replication origin start point for every created subscription, guaranteeing no transaction is lost or duplicated across the cutover.
4. **Controlled Recovery & Promotion**: Writes recovery parameters (`recovery_target_lsn`, `recovery_target_action = promote`, and safeguards against premature recovery termination) into a separate file `pg_createsubscriber.conf` included via `include_if_exists` from `postgresql.auto.conf`, then restarts the target server and waits (bounded by `--recovery-timeout`) until standby mode ends and read-write transactions are accepted. Once promoted, `pg_createsubscriber.conf` is renamed to `pg_createsubscriber.conf.disabled` so subsequent restarts do not reload it.
5. **Subscription Creation (No Data Copy) & Origin Advance**: Creates each subscription on the newly promoted target using the pre-created source slot, with `copy_data = false` and initially disabled so the replication origin progress can be pinned to the exact cutover LSN before enabling replication.
6. **Cleanup of Replicated Publications**: Drops any publications that were physically replicated onto the target prior to the cutover LSN, since they are unused on the subscriber.

## 3. Operational Caveats and Failure Handling

1. **Irreversible Conversion on Promotion**: Once the target standby reaches `recovery_target_lsn` and promotes to a new timeline, it can no longer resume physical streaming from the old primary. Always take a snapshot or confirm `--dry-run` checks first.
2. **Orphaned Slots on Aborted Runs**: If conversion fails after creating logical slots on the primary (for example, due to `--recovery-timeout` expiry), verify and clean up any `pg_createsubscriber_*` replication slots on the primary promptly so retained WAL does not fill primary disk storage.
3. **`--publication` vs. `--all` Exclusivity**: Explicit `--publication` reuse (useful for selective table replication) cannot be combined with `--all` (which converts every non-template database on the cluster).

## 4. Operator Runbook

The step-by-step conversion procedure — `--dry-run`-first execution,
`--recovery-timeout` sizing, verification, and post-failure cleanup of
`pg_createsubscriber_*` slots and publications on the primary — is in
[`RUNBOOK.md`](./RUNBOOK.md) (issue #26946).
