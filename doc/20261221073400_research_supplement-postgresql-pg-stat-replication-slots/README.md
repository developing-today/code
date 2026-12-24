# Research Supplement: PostgreSQL -- `pg_stat_replication_slots`

- **Track / Slice**: Track H (`H637-H639`)
- **Batch**: `21513-b481` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _Section 27.2: The Cumulative Statistics System (`pg_stat_replication_slots`)_, `https://www.postgresql.org/docs/current/monitoring-stats.html` (supplemented by pgPedia `https://pgpedia.info/p/pg_stat_replication_slots.html`)

## 1. Purpose and Scope

Introduced in PostgreSQL 14, `pg_stat_replication_slots` exposes one row per logical replication slot, tracking cumulative statistics for logical decoding -- specifically how often in-progress transactions exceed `logical_decoding_work_mem` in the `ReorderBuffer` and must either spill to disk or stream incrementally to subscribers.

## 2. View Columns

| Column         | Semantics                                                                                          |
| -------------- | -------------------------------------------------------------------------------------------------- |
| `slot_name`    | Name of the logical replication slot.                                                              |
| `spill_txns`   | Number of transactions spilled to disk after decoded changes exceeded `logical_decoding_work_mem`. |
| `spill_count`  | Number of individual spill events to disk while decoding transactions for this slot.               |
| `spill_bytes`  | Total volume of decoded transaction data written to disk during spills.                            |
| `stream_txns`  | Number of in-progress transactions streamed to the output plugin when streaming mode is enabled.   |
| `stream_count` | Number of times in-progress transactions were streamed out of the `ReorderBuffer`.                 |
| `stream_bytes` | Total volume of decoded transaction data streamed for in-progress transactions.                    |
| `total_txns`   | Total number of decoded transactions sent to the decoding output plugin.                           |
| `total_bytes`  | Total volume of decoded transaction data sent to the decoding output plugin.                       |
| `stats_reset`  | Timestamp when these slot statistics were last reset.                                              |

## 3. Tuning and Persistence Behavior

- **Tuning `logical_decoding_work_mem`**: High `spill_txns`, `spill_count`, and `spill_bytes` relative to `total_txns`/`total_bytes` indicate that large transactions are thrashing disk I/O inside `ReorderBuffer`; raising `logical_decoding_work_mem` (or enabling streaming logical replication) reduces spill overhead and replication lag.
- **Shared-Memory Persistence**: Like other PostgreSQL cumulative statistics views, counters live in shared memory, persist across clean shutdowns via the `pg_stat` subdirectory, and reset on crash recovery, immediate shutdown, base backup startup, or point-in-time recovery.

## 4. Specification-Generation Relevance

1. **Memory-to-Disk Spill Observability**: Exposing paired `(txns, count, bytes)` tuples for both spill and streaming paths lets capacity planners distinguish many small spills from a single huge transaction.
