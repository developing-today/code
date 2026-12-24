# Research Supplement: PostgreSQL -- `pg_stat_progress_basebackup` System View

- **Primary source**: PostgreSQL Official Documentation, Chapter 27 "Monitoring Database Activity" -- Section 27.4 "Progress Reporting" (`pg_stat_progress_basebackup`).
- **Canonical URL**: `https://www.postgresql.org/docs/current/progress-reporting.html#BASEBACKUP-PROGRESS-REPORTING`
- **Track / Batch**: Track H (`H679-H681`) / `21513-b513`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

Introduced in PostgreSQL 13, `pg_stat_progress_basebackup` provides live progress visibility on the **source server** for every active `BASE_BACKUP` replication command (typically initiated by `pg_basebackup` or a backup orchestrator using the streaming replication protocol). Each active walsender executing a base backup appears as one row in the view until the backup completes or aborts.

## 2. Schema and Column Semantics

| Column                 | Type      | Meaning                                                                                                                |
| ---------------------- | --------- | ---------------------------------------------------------------------------------------------------------------------- |
| `pid`                  | `integer` | Process ID of the `walsender` backend performing the base backup.                                                      |
| `phase`                | `text`    | Current processing phase of the backup lifecycle.                                                                      |
| `backup_total`         | `bigint`  | Estimated total bytes to stream (`NULL` if size estimation was disabled via `--no-estimate-size` or not yet computed). |
| `backup_streamed`      | `bigint`  | Total bytes streamed so far during the `streaming database files` phase.                                               |
| `tablespaces_total`    | `bigint`  | Total number of tablespaces to be backed up.                                                                           |
| `tablespaces_streamed` | `bigint`  | Number of tablespaces completely streamed so far.                                                                      |

## 3. Lifecycle Phases

A `BASE_BACKUP` walsender progresses through six ordered phases:

1. **`initializing`**: Preparing to start the backup.
2. **`waiting for checkpoint to finish`**: Waiting for the starting checkpoint (`--checkpoint=fast` vs. `spread`) to complete before streaming data files. Long stalls here indicate spread-checkpoint throttling (`checkpoint_completion_target`) or heavy dirty-buffer flush load.
3. **`estimating backup size`**: Walking the data directory and tablespaces to populate `backup_total` (skipped when `--no-estimate-size` is passed).
4. **`streaming database files`**: Reading and transmitting relation files; `backup_streamed` and `tablespaces_streamed` advance monotonically. Note that `backup_streamed` can exceed `backup_total` if relations grow concurrently during the backup.
5. **`waiting for wal archiving to finish`**: Waiting for the end-of-backup WAL segment to archive (`archive_command`) so the backup is self-consistent. Stalls here signal a wedged or slow WAL archiver.
6. **`transferring wal files`**: Streaming required WAL segments when `WAL` inclusion (`-X fetch`) is requested.

## 4. Operational Monitoring Query

```sql
SELECT
  pid,
  phase,
  pg_size_pretty(backup_streamed) AS streamed,
  pg_size_pretty(backup_total) AS total_est,
  CASE
    WHEN backup_total IS NULL OR backup_total = 0 THEN NULL
    ELSE round(100.0 * backup_streamed / backup_total, 1)
  END AS pct_complete,
  tablespaces_streamed || '/' || tablespaces_total AS tablespaces
FROM pg_stat_progress_basebackup;
```

## 5. Practical Operational Notes

- **Percentage > 100%**: Monitoring alerts should clamp or allow `backup_streamed > backup_total` because `backup_total` is a point-in-time estimate before concurrent writes expand tables.
- **Throttling visibility**: Combine `pg_stat_progress_basebackup` with `pg_stat_activity` (`wait_event_type`, `wait_event`) to distinguish `--max-rate` throttling (`BaseBackupThrottle`) from disk I/O bottlenecks or stalled `archive_command` execution.
