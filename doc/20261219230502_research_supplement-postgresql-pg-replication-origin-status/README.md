# Research Supplement: PostgreSQL 19 `pg_replication_origin_status` System View (H550-H552)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track H (`H550-H552`)
- **Primary Source**: [PostgreSQL 19 Documentation: 53.21. `pg_replication_origin_status`](https://www.postgresql.org/docs/current/view-pg-replication-origin-status.html)

## Overview

The read-only PostgreSQL system view `pg_replication_origin_status` (Chapter 53.21) reports how far logical replication replay has progressed for each configured replication origin (Chapter 48). It pairs each origin's remote LSN watermark with the local node's corresponding LSN so replication consumers can resume cleanly after restarts without replaying already-applied transactions.

## Columns and Durability Semantics

1. **Origin Identification (`local_id`)**:
   - `local_id` (`oid`, referencing `pg_replication_origin`) identifies the local catalog entry for the replication origin being tracked.
2. **Remote vs. Local LSN Pairing (`remote_lsn` and `local_lsn`)**:
   - `remote_lsn`: The origin node's Log Sequence Number (LSN) up to which data has been replicated to this node.
   - `local_lsn` (`pg_lsn`): This node's LSN at which `remote_lsn` was replicated. PostgreSQL uses `local_lsn` to flush local commit records before persisting origin progress to disk when asynchronous commits are in use, preventing a crash from leaving origin progress ahead of durable local WAL.

## Relevance to `developing-today/code`

- **Crash-Safe Watermark Pairing (`pkgs/id` Sync Checkpoints)**: Storing both the remote peer's applied cursor (`remote_lsn`) and the local durability point (`local_lsn`) prevents advancing a sync checkpoint past unflushed local state under asynchronous persistence.
- **Idempotent Restart Resumption**: Exposing origin replay cursors in a read-only diagnostic view simplifies verifying multi-origin sync lag and diagnosing stuck consumers.

## References

- PostgreSQL 19 Documentation, "53.21. `pg_replication_origin_status`": https://www.postgresql.org/docs/current/view-pg-replication-origin-status.html
