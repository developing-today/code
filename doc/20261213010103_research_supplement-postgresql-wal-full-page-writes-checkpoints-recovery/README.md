# Track H Supplement (H112-H114): PostgreSQL WAL, full_page_writes, Checkpoints & Torn-Page Recovery

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines, SQL & Transactions) -- `H112`, `H113`, `H114`
- **Created**: 2026-12-13T01:01:00Z

## 1. Scope & Motivation

PostgreSQL enforces the Write-Ahead Logging (WAL) rule: WAL records describing
a page modification MUST be flushed to durable storage before the modified data
page is written to its heap or index file. However, because PostgreSQL pages
(default 8 KiB) are larger than typical hardware disk sectors (512 B or 4 KiB),
a power loss during a data-page write can leave a **torn page** on disk that
delta-only WAL replay cannot repair.

## 2. `full_page_writes` & `wal_compression` (`H112`)

- **Full-Page Images (FPIs)**: With `full_page_writes = on` (the default,
  reloadable via `SIGHUP`), PostgreSQL writes the **entire 8 KiB disk page**
  into WAL the **first time** that page is modified after each checkpoint. On
  crash recovery, replaying the FPI overwrites any torn on-disk page cleanly
  before subsequent delta WAL records apply.
- **Compressing FPIs (`wal_compression`)**: Frequent checkpoints amplify WAL
  volume because every hot page emits a fresh FPI after each checkpoint.
  Enabling `wal_compression` (`lz4` or `zstd` when compiled with support, or
  `pglz`) compresses FPIs in WAL and decompresses them during replay, trading a
  small amount of CPU for substantially lower WAL I/O and replication bandwidth.

## 3. Checkpoint Pacing & I/O Smoothing (`H113`)

| Parameter                             | Default        | Role in WAL & I/O Balance                                                                                                                                              |
| ------------------------------------- | -------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `checkpoint_completion_target`        | `0.9`          | Spreads dirty-buffer writes across 90% of the checkpoint interval to avoid I/O spikes; reducing it is discouraged                                                      |
| `checkpoint_timeout` / `max_wal_size` | `5min` / `1GB` | Controls how frequently checkpoints trigger; overly frequent checkpoints cause FPI write amplification, while overly sparse checkpoints lengthen crash-recovery replay |

- **Checkpoint Is Not a Backup**: A checkpoint establishes a WAL crash-recovery
  milestone; it does not protect against storage failure, accidental drops, or
  corrupted data directories (which require base backups + WAL archiving/PITR).

## 4. Operational Guardrails (`H114`)

- **Never Disable `full_page_writes` on Standard Filesystems**: Disabling
  `full_page_writes` is unsafe unless the underlying filesystem guarantees
  atomic 8 KiB page writes (such as copy-on-write filesystems configured with
  matching record sizes and verified power-loss barriers).
- **Watch for Checkpoint-Induced WAL Spikes**: If `pg_stat_bgwriter` /
  `pg_stat_checkpointer` shows frequent requested (size-driven) checkpoints,
  raising `max_wal_size` and enabling `wal_compression = lz4` or `zstd` reduces
  both FPI churn and write latency jitter.

## 5. Primary References

- PostgreSQL Documentation -- 19.5. Write Ahead Log (`full_page_writes`, `wal_compression`, `checkpoint_completion_target`):
  https://www.postgresql.org/docs/current/runtime-config-wal.html
- PostgreSQL Parameter Reference (`full_page_writes`):
  https://postgresqlco.nf/doc/en/param/full_page_writes/
