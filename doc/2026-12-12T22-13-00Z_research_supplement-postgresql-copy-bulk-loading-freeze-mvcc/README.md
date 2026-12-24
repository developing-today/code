# Track H Supplement (H103-H105): PostgreSQL COPY Bulk Loading, Formats & COPY FREEZE MVCC Visibility Trade-Offs

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines & Query Execution) -- `H103`, `H104`, `H105`
- **Created**: 2026-12-12T22:13:00Z

## 1. Scope & Motivation

PostgreSQL `COPY` moves large datasets directly between tables and files or
client streams (`STDIN`/`STDOUT`), bypassing per-statement SQL parsing and
planning overhead. Pairing `COPY FROM` with `FREEZE` eliminates subsequent
autovacuum freezing writes on freshly populated tables, but it intentionally
relaxes standard MVCC snapshot isolation rules and carries strict table-type
restrictions.

## 2. Formats & Core Semantics (`H103`)

| Format               | Characteristics                                                            | Best Fit                                                                            |
| -------------------- | -------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| **`TEXT` (default)** | Tab-delimited, backslash-escaped (`\N` for `NULL`)                         | General PostgreSQL-to-PostgreSQL text streaming and `pg_dump`                       |
| **`CSV`**            | RFC-style quoting, configurable `DELIMITER`, `HEADER`, and `NULL` string   | Interchanging tabular extracts with spreadsheets, ETL pipelines, and external tools |
| **`BINARY`**         | Internal PostgreSQL binary representation (type- and endianness-sensitive) | Maximum-speed loads between identical PostgreSQL versions/architectures             |

## 3. `COPY FREEZE` Restrictions & MVCC Visibility Caveat (`H104`)

- **Direction & Table Restrictions**: `FREEZE` is permitted **only** on
  `COPY FROM` and is **not supported** on partitioned tables or foreign tables.
  It is intended for initial bulk population of a newly created or truncated
  table within the same transaction.
- **MVCC Visibility Violation**: Because `COPY FREEZE` marks loaded tuples as
  already frozen upon commit, **all other concurrent sessions immediately see
  the loaded rows once the transaction completes**, even transactions whose
  snapshots began earlier. PostgreSQL explicitly warns that this violates
  normal MVCC snapshot visibility rules.

## 4. Operational Bulk-Loading Checklist (`H105`)

- **Drop/Recreate Secondary Indexes**: For multi-million-row initial loads,
  loading into an unindexed table via `COPY FROM` and creating B-tree/GIN
  indexes afterward is substantially faster and yields denser index pages than
  maintaining indexes per row.
- **Guard `COPY FREEZE` Usage**: Reserve `COPY FREEZE` for isolated staging
  tables or maintenance windows where concurrent `REPEATABLE READ` /
  `SERIALIZABLE` readers will not observe unexpected phantom rows.

## 5. Primary References

- PostgreSQL Documentation -- `COPY` SQL Command Reference (`FREEZE`, `FORMAT`, `CSV`, `BINARY`):
  https://www.postgresql.org/docs/current/sql-copy.html
