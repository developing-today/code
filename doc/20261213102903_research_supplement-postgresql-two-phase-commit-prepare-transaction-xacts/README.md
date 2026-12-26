# Research Supplement: PostgreSQL Two-Phase Commit (`PREPARE TRANSACTION`) & `max_prepared_transactions`

- **Batch**: `21513-b105` (`code-producer-seat`)
- **Track / Cells**: Track H (`H136`-`H138`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the mechanics, replication constraints, and operational hazards of PostgreSQL Two-Phase Commit (2PC) from the [PostgreSQL PREPARE TRANSACTION Documentation](https://www.postgresql.org/docs/current/sql-prepare-transaction.html) and [PostgreSQL Hot Standby Documentation](https://www.postgresql.org/docs/current/hot-standby.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Lifecycle & Durability Semantics

- **Intended Audience**: `PREPARE TRANSACTION '<gid>'` is designed exclusively for external distributed transaction managers coordinating atomic global transactions across multiple databases or transactional resources -- not for routine application or interactive sessions.
- **Session Detachment & Crash Survival**: Executed inside a `BEGIN` transaction block, `PREPARE TRANSACTION` flushes the transaction state to WAL and detaches it from the originating backend session. The prepared transaction survives server crashes and restarts until resolved via `COMMIT PREPARED '<gid>'` or `ROLLBACK PREPARED '<gid>'`.
- **Restrictions**: Transactions that performed operations involving temporary tables or the session's temporary namespace cannot be prepared. Two-phase commit commands (`PREPARE TRANSACTION`, `COMMIT PREPARED`, `ROLLBACK PREPARED`) are disallowed on Hot Standby read-only replicas because even read-only prepared transactions must write WAL during the prepare phase.

### 2.2 `max_prepared_transactions` & Hot Standby Ordering

- **Default Disabled (`0`)**: PostgreSQL recommends keeping `max_prepared_transactions = 0` unless an external transaction manager is actively deployed to track and close prepared transactions promptly, preventing accidental orphaned prepared transactions.
- **Hot Standby Sizing Rule**: Standby servers MUST have `max_prepared_transactions` set **greater than or equal to** the primary's value. When increasing `max_prepared_transactions`, raise and restart all standby servers **before** raising the primary; when decreasing, lower the primary **first**.

### 2.3 Orphan Prepared Transaction Hazards (`pg_prepared_xacts`)

A prepared transaction left unresolved in `pg_prepared_xacts`:

- **Retains all locks** acquired before `PREPARE TRANSACTION`, blocking DDL and conflicting DML indefinitely.
- **Pins the global `xmin` / vacuum horizon**, preventing `VACUUM` and `autovacuum` from reclaiming dead tuples and eventually driving the cluster into **transaction ID (XID) wraparound protection** if left unresolved.

## 3. Architecture & Operational Guardrails

| Hazard                                          | Root Cause                                                                                | Guardrail                                                                                                                   |
| ----------------------------------------------- | ----------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| Unbounded table bloat and XID wraparound freeze | Orphaned entry in `pg_prepared_xacts` pins vacuum horizon even with aggressive autovacuum | Monitor `pg_prepared_xacts` age (`now() - prepared`) and alert on any prepared transaction older than a few seconds/minutes |
| Standby recovery halts after config change      | Primary `max_prepared_transactions` raised above standby value                            | Always increase `max_prepared_transactions` on all standbys first, then on the primary                                      |
| Accidental 2PC usage in standard app clusters   | Leaving `max_prepared_transactions > 0` without a 2PC coordinator                         | Keep `max_prepared_transactions = 0` unless a dedicated distributed transaction manager owns recovery                       |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [PREPARE TRANSACTION -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/sql-prepare-transaction.html)
- [Hot Standby (Chapter 26.4) -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/hot-standby.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Standby recovery halts after config change | Primary `max_prepared_transactions` raised above standby value | Always increase `max_prepared_transactions` on all standbys first, then on the primary |
  | Accidental 2PC usage in standard app clusters | Leaving `max_prepared_transactions > 0` without a 2PC coordinator | Keep `max_prepared_transactions = 0` unless a dedicated distributed transaction manager owns recovery |
