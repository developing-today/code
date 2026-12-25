# PostgreSQL `pg_rewind`: Synchronizing Diverged Cluster Timelines Without Full Base Backups

- **Track / Cells**: Track H (`H355`-`H357`)
- **Batch**: `21513-b270`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

**`pg_rewind`** is a PostgreSQL administrative utility that synchronizes a diverged target data directory with another copy of the same cluster (the source) after their WAL timelines have diverged -- most commonly to rejoin a former primary server as a streaming standby following failover, or to rewind a promoted standby back onto the original timeline.

Unlike taking a fresh `pg_basebackup` or running `rsync`, `pg_rewind` avoids comparing or transferring unchanged relation blocks across multi-terabyte clusters. Instead, it scans the target cluster's WAL from the point of timeline divergence to identify only the relation blocks modified on the diverged branch, then copies those specific blocks (plus new relation files, configuration files, and post-divergence WAL segments) from the source cluster.

## Mandatory Prerequisites

Before `pg_rewind` can operate on a target cluster:

1. **Hint-Bit Logging**: The target cluster must have either **`wal_log_hints = on`** in `postgresql.conf` OR **data checksums enabled** at `initdb` time (enabled by default in modern PostgreSQL). Without one of these, hint-bit-only page modifications are not recorded in WAL and could be missed during rewind.
2. **Full-Page Writes**: `full_page_writes` must be `on` (the default).
3. **Clean Target Shutdown**: The target server must be shut down cleanly before running `pg_rewind` (if it crashed, start and cleanly stop it in single-user or normal recovery first so `pg_control` is clean).
4. **Target WAL Availability Back to Divergence**: `pg_rewind` needs WAL in the target cluster's `pg_wal` directory reaching back to the last checkpoint before the point of divergence. If old segments were recycled, operators can pass `-c` / `--restore-target-wal` so `pg_rewind` invokes the target's `restore_command` to fetch missing WAL from the archive.

## Copy Mechanics and Post-Rewind Consistency

- **What Is Copied**:
  - Only relation blocks modified on the target after divergence are overwritten from the source (`--source-pgdata` for an offline source directory, or `--source-server` for a live source instance).
  - WAL segments _prior_ to divergence are **not** copied; WAL segments generated _after_ divergence are copied in full, along with all non-relation and configuration files.
- **WAL Replay Is Required After Rewind**: Immediately after `pg_rewind` finishes, the target data directory is analogous to an unrecovered base backup. When the target starts again, PostgreSQL enters archive recovery and replays all source WAL from the last checkpoint before divergence to reach a consistent state. If any required source WAL was already removed from the source, configure `recovery.signal` and `restore_command` before starting the target.
- **Operational Flags**:
  - `-P` / `--progress`: Prints approximate transfer progress.
  - `--config-file`: Specifies an alternate `postgresql.conf` location for the target cluster.
  - `-N` / `--no-sync`: Skips `fsync` of written files (for testing only; unsafe in production).

## Primary Sources

- [PostgreSQL Documentation: pg_rewind](https://www.postgresql.org/docs/current/app-pgrewind.html)
  - WAL segments *prior* to divergence are **not** copied; WAL segments generated *after* divergence are copied in full, along with all non-relation and configuration files.
