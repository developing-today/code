# Research Supplement: PostgreSQL pg_prepared_xacts System View

- **Batch**: `21513-b393` (Track H, cells `H520-H522`)
- **Primary Sources**:
  - PostgreSQL Documentation, _pg_prepared_xacts_: <https://www.postgresql.org/docs/current/view-pg-prepared-xacts.html>
  - PostgreSQL Documentation, _PREPARE TRANSACTION_: <https://www.postgresql.org/docs/current/sql-prepare-transaction.html>

## 1. Purpose and Two-Phase Commit Lifecycle

`pg_catalog.pg_prepared_xacts` displays one row per transaction currently in the prepared state for two-phase commit (created via `PREPARE TRANSACTION '<gid>'`, where `<gid>` is a unique string literal under 200 bytes). Each entry persists across server restarts and is removed only when an external coordinator or administrator executes `COMMIT PREPARED` or `ROLLBACK PREPARED`.

## 2. Schema

| Column        | Type          | Semantics                                                               |
| ------------- | ------------- | ----------------------------------------------------------------------- |
| `transaction` | `xid`         | Numeric transaction identifier of the prepared transaction.             |
| `gid`         | `text`        | Global transaction identifier assigned by `PREPARE TRANSACTION`.        |
| `prepared`    | `timestamptz` | Timestamp when the transaction entered the prepared state.              |
| `owner`       | `name`        | Role (`pg_authid.rolname`) that executed the transaction.               |
| `database`    | `name`        | Database (`pg_database.datname`) in which the transaction was prepared. |

## 3. Operational Caveats

- **VACUUM & Wraparound Risk**: Leaving prepared transactions unresolved for long periods holds back the global xmin horizon, blocking `VACUUM` from reclaiming dead tuples and, in extreme cases, risking transaction ID wraparound shutdown. Monitor `now() - prepared` continuously when `max_prepared_transactions > 0`.
- **Snapshot Locking**: Querying `pg_prepared_xacts` momentarily locks internal transaction manager data structures to copy a consistent snapshot; avoid aggressive high-frequency polling on busy servers.

## 4. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the PostgreSQL documentation URLs resolve.

- PostgreSQL Documentation, _pg_prepared_xacts_: <https://www.postgresql.org/docs/current/view-pg-prepared-xacts.html>
- PostgreSQL Documentation, _PREPARE TRANSACTION_: <https://www.postgresql.org/docs/current/sql-prepare-transaction.html>
  | Column | Type | Semantics |
  | --- | --- | --- |
  | `transaction` | `xid` | Numeric transaction identifier of the prepared transaction. |
  | `gid` | `text` | Global transaction identifier assigned by `PREPARE TRANSACTION`. |
  | `prepared` | `timestamptz` | Timestamp when the transaction entered the prepared state. |
  | `owner` | `name` | Role (`pg_authid.rolname`) that executed the transaction. |
  | `database` | `name` | Database (`pg_database.datname`) in which the transaction was prepared. |
