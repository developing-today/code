# Research Supplement: PostgreSQL `pg_receivewal`

- **Batch**: `21513-b276`
- **Track / Cells**: Track H (`H364`-`H366`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Real-Time WAL Archiving Architecture

`pg_receivewal` connects to a running PostgreSQL cluster over the **streaming replication protocol** (requiring a role with `REPLICATION` privilege or superuser, a matching `pg_hba.conf` replication entry, and available `max_wal_senders`) and writes Write-Ahead Log (WAL) segments continuously to a local archive directory (`-D` / `--directory`) for Point-in-Time Recovery (PITR).

Unlike `archive_command` or `archive_library`, which only archive completed WAL segments, `pg_receivewal` streams WAL records in real time as they are generated, eliminating the need for `archive_timeout` to bound RPO. Actively streamed segments are written with a `.partial` suffix and renamed to their final segment name upon completion.

## 2. Durability, Synchronous Mode, and Pitfalls

| Flag / Setting                              | Behavior & Operational Caveat                                                                                                                                                                                                                                                                              |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Default (async flush)                       | Flushes WAL data to disk only when a segment file closes; minimizes fsync overhead but leaves in-flight partial segments vulnerable to crash loss.                                                                                                                                                         |
| `--synchronous`                             | Flushes received WAL data to disk immediately and sends a status feedback packet back to the primary regardless of `--status-interval`. Required when acting as a synchronous WAL receiver.                                                                                                                |
| `synchronous_commit = remote_apply` Warning | Because `pg_receivewal` **never replays WAL**, it must NOT match `synchronous_standby_names` when `synchronous_commit = remote_apply`; otherwise commits will block indefinitely waiting for apply confirmation.                                                                                           |
| `--slot=slotname`                           | Binds to an existing physical replication slot (`--create-slot` / `--drop-slot` manage lifecycle) and reports flush positions so the primary retains unstreamed WAL. Pair with `max_slot_wal_keep_size` (and `idle_replication_slot_timeout` on PG 18+) to prevent disk exhaustion if the consumer stalls. |
| `--compress=method[:detail]`                | Supports `gzip` (`.gz`), `lz4` (`.lz4`, when built `--with-lz4`), or `none`, with optional compression level (`level=N`).                                                                                                                                                                                  |
| Reconnect & Signals                         | Retries non-fatal connection drops indefinitely unless `-n` (`--no-loop`) is passed; exits cleanly with status `0` on `SIGINT` or `SIGTERM`.                                                                                                                                                               |

## 3. Operational Checklist for Near-Zero RPO PITR

1. Create a dedicated physical replication slot (`pg_receivewal --slot=<name> --create-slot`) and set a distinct `application_name` if `synchronous_commit = remote_apply` is used elsewhere.
2. Enable `--synchronous` when using `pg_receivewal` in synchronous archiving topologies, and monitor `pg_replication_slots` (`restart_lsn`, `wal_status`) so stopped archivers do not fill `pg_wal`.
3. Ensure downstream restore scripts handle `.gz` or `.lz4` suffixes when `--compress` is active.

## 4. Primary Sources

- [PostgreSQL Documentation: pg_receivewal](https://www.postgresql.org/docs/current/app-pgreceivewal.html)

## Follow-up

- [RUNBOOK.md](RUNBOOK.md) — synchronous archiving and slot-retention runbook (#27084).
