# Track H Supplement (H88-H90): PostgreSQL Declarative Partitioning & DETACH CONCURRENTLY

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Storage, Databases & Data Engines) -- `H88`, `H89`, `H90`
- **Created**: 2026-12-12T16:12:00Z

## 1. Scope & Motivation

Very large append-heavy PostgreSQL tables (events, audit logs, time-series
measurements) suffer from index bloat, slow `VACUUM` cycles, and expensive bulk
`DELETE` retention sweeps. Declarative table partitioning (`PARTITION BY RANGE`,
`LIST`, or `HASH`) splits one logical parent table into physical child
partitions so queries prune irrelevant partitions and retention drops old data
in milliseconds via `DETACH PARTITION` + `DROP TABLE` instead of row-by-row
deletes.

## 2. Partitioning Strategies & Bound Semantics (`H88`)

| Strategy                 | Partition Key Rule                                                                                                                                                      | Best-Fit Workload                                                                                             |
| ------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------- |
| **`PARTITION BY RANGE`** | Half-open intervals **`[lower, upper)`** -- lower bound is **inclusive**, upper bound is **exclusive** (e.g., `1..10` and `10..20` places `10` in the second partition) | Time-series, event logs, monotonic ID ranges with scheduled retention                                         |
| **`PARTITION BY LIST`**  | Explicit discrete key values per partition (`FOR VALUES IN (...)`)                                                                                                      | Tenant/region isolation with a bounded, known set of categories                                               |
| **`PARTITION BY HASH`**  | Modulus + remainder (`MODULUS m, REMAINDER r`)                                                                                                                          | Uniformly spreading writes/indexes across fixed shards when no natural range key exists                       |
| **`DEFAULT` Partition**  | Catches rows matching no explicit child bound                                                                                                                           | Safety net, **but** attaching a new partition requires scanning `DEFAULT` to verify no conflicting rows exist |

## 3. Online Lifecycle: `ATTACH` & `DETACH PARTITION CONCURRENTLY` (`H89`)

- **Lock Hazard of Plain `DETACH PARTITION`**:
  `ALTER TABLE parent DETACH PARTITION child;` acquires an
  **`ACCESS EXCLUSIVE`** lock on the parent table, blocking all concurrent
  reads and writes until the lock is granted.
- **Online Detach with `CONCURRENTLY`**:
  `ALTER TABLE parent DETACH PARTITION child CONCURRENTLY;` avoids holding an
  `ACCESS EXCLUSIVE` lock on the parent table, allowing concurrent queries to
  continue while PostgreSQL waits out older transactions. The detached child
  remains a standalone table (ready for `pg_dump`/`COPY` archival or
  `DROP TABLE`), and its attached indexes/cloned triggers are cleanly detached.
  If interrupted mid-flight, finish with `DETACH PARTITION child FINALIZE`.
- **Pre-Building Indexes Before `ATTACH PARTITION`**: When attaching an
  existing table, create matching indexes and a `CHECK` constraint matching the
  target range on the child table _first_ so `ATTACH PARTITION` attaches the
  existing index without rebuilding it under lock and skips a full table scan.

## 4. Partitioning Constraints & Anti-Patterns (`H90`)

- **Unique & Primary Keys Must Include All Partition Key Columns**: PostgreSQL
  enforces uniqueness per-partition, not globally across partitions; every
  `PRIMARY KEY` or `UNIQUE` constraint on a partitioned table must include the
  partition key.
- **Avoid Over-Partitioning**: Thousands of tiny partitions inflate query
  planning time and lock-table memory when queries cannot statically prune at
  plan time. Keep partition counts in the tens to low hundreds (e.g., monthly
  or weekly range partitions rather than hourly unless volume demands it).

## 5. Primary References

- PostgreSQL Documentation -- Section 5.13 Table Partitioning (`RANGE`/`LIST`/`HASH`, bounds, `DETACH PARTITION CONCURRENTLY`):
  https://www.postgresql.org/docs/current/ddl-partitioning.html
- PostgreSQL Documentation -- `ALTER TABLE` (`ATTACH PARTITION`, `DETACH PARTITION [CONCURRENTLY | FINALIZE]`):
  https://www.postgresql.org/docs/current/sql-altertable.html
  | Strategy | Partition Key Rule | Best-Fit Workload |
  | --- | --- | --- |
  | **`PARTITION BY RANGE`** | Half-open intervals **`[lower, upper)`** -- lower bound is **inclusive**, upper bound is **exclusive** (e.g., `1..10` and `10..20` places `10` in the second partition) | Time-series, event logs, monotonic ID ranges with scheduled retention |
  | **`PARTITION BY LIST`** | Explicit discrete key values per partition (`FOR VALUES IN (...)`) | Tenant/region isolation with a bounded, known set of categories |
  | **`PARTITION BY HASH`** | Modulus + remainder (`MODULUS m, REMAINDER r`) | Uniformly spreading writes/indexes across fixed shards when no natural range key exists |
  | **`DEFAULT` Partition** | Catches rows matching no explicit child bound | Safety net, **but** attaching a new partition requires scanning `DEFAULT` to verify no conflicting rows exist |
  target range on the child table _first_ so `ATTACH PARTITION` attaches the
