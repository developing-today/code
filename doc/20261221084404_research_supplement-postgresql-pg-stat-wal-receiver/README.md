# Research Supplement: PostgreSQL `pg_stat_wal_receiver` Dynamic Statistics View

- **Track / Slice**: Track H (H640-H642)
- **Batch**: `21513-b483` (`offset-producer-seat`)
- **Base Commit**: `402ea62c4c2bc38c68dc1f11df9ec82a1bdf89ec`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _Chapter 27.2: The Cumulative Statistics System -- Dynamic Statistics Views (`pg_stat_wal_receiver`)_ ([postgresql.org/docs/current/monitoring-stats.html](https://www.postgresql.org/docs/current/monitoring-stats.html)); pgPedia reference ([pgpedia.info/p/pg_stat_wal_receiver.html](https://pgpedia.info/p/pg_stat_wal_receiver.html))

## 1. Role and Scope

Introduced in PostgreSQL 9.6, `pg_stat_wal_receiver` is a **dynamic statistics view** (independent of the cumulative statistics subsystem) that exposes at most **one row** on a physical standby server, describing the live state of the standby's WAL receiver process and its upstream connection to the primary (or cascading standby).

- On a primary server (or a standby whose WAL receiver is not running), `pg_stat_wal_receiver` returns **zero rows**.
- It is the standby-side counterpart to `pg_stat_replication` on the primary (which exposes one row per WAL sender process).

## 2. Receiver Lifecycle States (`status`)

The `status` column reflects the internal `WalRcvState` of the WAL receiver process:

| `status` Value | Internal Enum       | Meaning                                                                                                         |
| -------------- | ------------------- | --------------------------------------------------------------------------------------------------------------- |
| `stopped`      | `WALRCV_STOPPED`    | WAL receiver is not running.                                                                                    |
| `starting`     | `WALRCV_STARTING`   | WAL receiver is starting up and establishing the upstream connection.                                           |
| `streaming`    | `WALRCV_STREAMING`  | Actively streaming WAL records from the upstream sender.                                                        |
| `waiting`      | `WALRCV_WAITING`    | Connected and waiting for new startup/timeline instructions after reaching end-of-timeline or pause conditions. |
| `restarting`   | `WALRCV_RESTARTING` | Restarting the stream (for example, following configuration reload or timeline switch).                         |
| `stopping`     | `WALRCV_STOPPING`   | Shutting down cleanly.                                                                                          |

## 3. Key Diagnostic Columns

Operative columns surfaced by `pg_stat_wal_receiver` for standby health checks include:

- **Process & state**: `pid` (`integer`), `status` (`text`).
- **Stream starting position**: `receive_start_lsn` (`pg_lsn`) and `receive_start_tli` (`integer`) -- the first WAL location and timeline used when the WAL receiver started.
- **Upstream identity & slot**: `sender_host`, `sender_port`, and `slot_name` (identifying the upstream server and physical replication slot bound to this standby, when configured).

## 4. Standby Monitoring and Alerting Patterns

For PostgreSQL physical-standby observability:

1. **Alert on zero rows or non-`streaming` status on standbys**: Pair `pg_is_in_recovery()` with `pg_stat_wal_receiver`: if `pg_is_in_recovery()` is `true` yet `pg_stat_wal_receiver` returns 0 rows (or stays in `starting`/`restarting`/`waiting` beyond a short grace window), streaming replication is disconnected and the standby is relying solely on archive recovery or falling behind.
2. **Correlate standby receiver with primary sender**: Match `slot_name`, `sender_host`, and `sender_port` from `pg_stat_wal_receiver` on the standby against `pg_stat_replication` and `pg_stat_replication_slots` on the primary to distinguish network disconnection from slow WAL replay.
3. **Track timeline switches via `receive_start_tli`**: Unexpected increments in `receive_start_tli` or resets of `receive_start_lsn` provide an immediate signal of upstream failover or receiver restarts.
