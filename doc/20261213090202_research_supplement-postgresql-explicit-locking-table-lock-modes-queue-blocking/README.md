# Research Supplement: PostgreSQL Explicit Locking & Table-Level Lock Modes (`13.3`)

- **Batch**: `21513-b103` (`code-producer-seat`)
- **Track / Cells**: Track H (`H133`-`H135`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL table-level lock modes, conflict matrices, and FIFO lock-queue blocking mechanics from [PostgreSQL Documentation: 13.3 Explicit Locking](https://www.postgresql.org/docs/current/explicit-locking.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Table-Level Lock Hierarchy & Key Conflict Boundaries

PostgreSQL defines eight table-level lock modes ordered from weakest to strongest:

1. **`ACCESS SHARE`**: Acquired by `SELECT`. Conflicts **only** with `ACCESS EXCLUSIVE`.
2. **`ROW SHARE` / `ROW EXCLUSIVE`**: Acquired by `SELECT FOR UPDATE/SHARE` and DML (`INSERT`/`UPDATE`/`DELETE`/`MERGE`). Compatible with reads and with each other.
3. **`SHARE UPDATE EXCLUSIVE`**: Acquired by `VACUUM` (non-`FULL`), `ANALYZE`, `CREATE INDEX CONCURRENTLY`, and safe `ALTER TABLE` subcommands (e.g., `VALIDATE CONSTRAINT`). Protects against concurrent schema changes and `VACUUM` while allowing concurrent reads and DML.
4. **`SHARE` / `SHARE ROW EXCLUSIVE`**: Acquired by non-concurrent `CREATE INDEX` (`SHARE`, blocks writes) and `CREATE TRIGGER` / `ALTER TABLE ADD FOREIGN KEY` (`SHARE ROW EXCLUSIVE`, blocks writes and self-conflicts).
5. **`EXCLUSIVE`**: Conflicts with `ROW SHARE`, `ROW EXCLUSIVE`, `SHARE UPDATE EXCLUSIVE`, `SHARE`, `SHARE ROW EXCLUSIVE`, `EXCLUSIVE`, and `ACCESS EXCLUSIVE` -- allowing **only concurrent `ACCESS SHARE` (reads)** to proceed in parallel.
6. **`ACCESS EXCLUSIVE`**: Acquired by `DROP TABLE`, `TRUNCATE`, `VACUUM FULL`, and many `ALTER TABLE` operations. Conflicts with **all** lock modes, including `ACCESS SHARE` (`SELECT`).

### 2.2 FIFO Lock-Queue Amplification During Online Migrations

PostgreSQL grants locks in **FIFO queue order** to prevent writer starvation. If a long-running `SELECT` (holding `ACCESS SHARE`) blocks an incoming `ALTER TABLE` waiting for `ACCESS EXCLUSIVE`, **every subsequent `SELECT` and DML statement** queues behind the waiting `ACCESS EXCLUSIVE` request -- halting all table traffic even before the DDL executes.

## 3. Architecture & Operational Guardrails

| Hazard                                                           | Root Cause                                                                                                                    | Guardrail                                                                                                              |
| ---------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- |
| Brief `ALTER TABLE` causes a full application outage             | Waiting `ACCESS EXCLUSIVE` request behind a long `SELECT` blocks all subsequent `ACCESS SHARE` queries in the FIFO lock queue | Set a short `SET LOCAL lock_timeout = '2s'` before every DDL statement and retry with backoff if acquisition times out |
| Online index build blocks all table writes                       | Running plain `CREATE INDEX` (takes `SHARE` lock) instead of `CREATE INDEX CONCURRENTLY` (`SHARE UPDATE EXCLUSIVE`)           | Always use `CREATE INDEX CONCURRENTLY` on live production tables                                                       |
| Constraint addition blocks concurrent DML during full table scan | `ALTER TABLE ... ADD CONSTRAINT` validates existing rows under `ACCESS EXCLUSIVE`                                             | Add constraints `NOT VALID` (brief `ACCESS EXCLUSIVE`) and then run `VALIDATE CONSTRAINT` (`SHARE UPDATE EXCLUSIVE`)   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [PostgreSQL Documentation: 13.3 Explicit Locking](https://www.postgresql.org/docs/current/explicit-locking.html)
