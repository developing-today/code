# Track H Supplement (H73-H75): PostgreSQL Routine Vacuuming, Autovacuum & XID Wraparound Prevention

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines, SQL & Indexing) -- `H73`, `H74`, `H75`
- **Created**: 2026-12-12T10:33:00Z

## 1. Scope & Motivation

PostgreSQL's MVCC storage engine marks updated and deleted row versions as dead
rather than overwriting them in place, and assigns 32-bit transaction IDs
(`XID`s) and multixact IDs (`MXID`s) to track row visibility. Without regular
`VACUUM` maintenance, tables accumulate dead-tuple bloat, index-only scans
degrade because the visibility map falls stale, and approaching 32-bit `XID`
wraparound eventually forces PostgreSQL to refuse new writes to prevent data
loss.

## 2. Vacuum Variants & Freeze Parameters (`H73`)

| Operation / Parameter                     | Purpose & Lock Behavior                                                                                             | Operational Notes                                                                                                           |
| ----------------------------------------- | ------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| **Standard `VACUUM`**                     | Reclaims reusable space inside heap pages, updates planner stats (`ANALYZE`) and visibility map, freezes old tuples | Runs concurrently with `SELECT`/`INSERT`/`UPDATE`/`DELETE` (blocks DDL like `ALTER TABLE`)                                  |
| **`VACUUM FULL`**                         | Rewrites entire table to compact disk space                                                                         | Acquires `ACCESS EXCLUSIVE` lock (blocks all reads and writes); avoid on live production tables                             |
| **`autovacuum_freeze_max_age`**           | Max transaction age of `pg_class.relfrozenxid` before forced anti-wraparound autovacuum                             | Launches anti-wraparound vacuum **even when autovacuum is globally disabled**; overridable per table via storage parameters |
| **`vacuum_failsafe_age`**                 | Emergency threshold where vacuum disables cost-based delays and index cleanup                                       | Prevents imminent wraparound outage on huge busy tables by running at full I/O speed                                        |
| **`autovacuum_multixact_freeze_max_age`** | Analogous freeze limit for `MultiXactId`s (`SELECT ... FOR SHARE` / FK locks)                                       | Monitor `mxid_age(relminmxid)` alongside `age(relfrozenxid)` on FK-heavy workloads                                          |

Primary references:

- PostgreSQL Official Documentation -- 24.1. Routine Vacuuming: https://www.postgresql.org/docs/current/routine-vacuuming.html
- PostgreSQL Official Documentation -- 19.10. Vacuuming Configuration (`autovacuum_freeze_max_age`, `vacuum_failsafe_age`): https://www.postgresql.org/docs/current/runtime-config-vacuum.html

## 3. Production Failure Modes (`H74`)

- **Long-Running Idle-in-Transaction Sessions Block Dead-Tuple Cleanup**: Even
  when autovacuum runs, it cannot reclaim tuples newer than the oldest open
  snapshot (including abandoned `idle in transaction` connections, old
  prepared transactions, or stalled logical replication slots).
- **Default Scale Factor Too Loose for Large Hot Tables**: Default
  `autovacuum_vacuum_scale_factor = 0.2` waits until 20% of a 100M-row table
  turns over before vacuuming, creating massive bloat spikes; override
  per-table `autovacuum_vacuum_scale_factor` (e.g., `0.01`--`0.02`) on
  high-churn tables.
- **Disabling Autovacuum Does Not Stop Anti-Wraparound Vacuums**: Turning off
  autovacuum only defers routine cleanup until `autovacuum_freeze_max_age`
  forces a disruptive full-table freeze storm across multiple tables at once.

## 4. Vacuum & Wraparound Guidelines for ID (`H75`)

1. **Alert on `max(age(relfrozenxid))` and `max(mxid_age(relminmxid))`**: Page
   well before wraparound failsafe thresholds so operators can clear blocking
   snapshots or tune worker budgets proactively.
2. **Enforce `idle_in_transaction_session_timeout` on Application Roles**:
   Prevent forgotten transactions from pinning the global `xmin` horizon and
   stalling autovacuum across the entire cluster.
3. **Tune Per-Table Autovacuum on High-Churn Queue/Ledger Tables**: Lower
   `autovacuum_vacuum_scale_factor` and keep `VACUUM FULL` out of routine
   maintenance runbooks.
   | Operation / Parameter | Purpose & Lock Behavior | Operational Notes |
   | --- | --- | --- |
   | **Standard `VACUUM`** | Reclaims reusable space inside heap pages, updates planner stats (`ANALYZE`) and visibility map, freezes old tuples | Runs concurrently with `SELECT`/`INSERT`/`UPDATE`/`DELETE` (blocks DDL like `ALTER TABLE`) |
   | **`VACUUM FULL`** | Rewrites entire table to compact disk space | Acquires `ACCESS EXCLUSIVE` lock (blocks all reads and writes); avoid on live production tables |
   | **`autovacuum_freeze_max_age`** | Max transaction age of `pg_class.relfrozenxid` before forced anti-wraparound autovacuum | Launches anti-wraparound vacuum **even when autovacuum is globally disabled**; overridable per table via storage parameters |
   | **`vacuum_failsafe_age`** | Emergency threshold where vacuum disables cost-based delays and index cleanup | Prevents imminent wraparound outage on huge busy tables by running at full I/O speed |
   | **`autovacuum_multixact_freeze_max_age`** | Analogous freeze limit for `MultiXactId`s (`SELECT ... FOR SHARE` / FK locks) | Monitor `mxid_age(relminmxid)` alongside `age(relfrozenxid)` on FK-heavy workloads |
