# PostgreSQL `pg_test_fsync` and `pg_test_timing`: WAL Sync Method Benchmarking, FUA vs. Flush Semantics, and Monotonic Clock Overhead

- **Track / Matrix Cells**: Track H (`H346`-`H348`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b263` (`offset-producer-seat`)
- **Primary Sources**:
  - PostgreSQL Documentation: `pg_test_fsync`: https://www.postgresql.org/docs/current/pgtestfsync.html
  - PostgreSQL Documentation: `pg_test_timing`: https://www.postgresql.org/docs/current/pgtesttiming.html
  - PostgreSQL Source Code Reference (`src/bin/pg_test_fsync/pg_test_fsync.c`): https://doxygen.postgresql.org/pg__test__fsync_8c.html
  - Tanel Poder, "Using Postgres pg_test_fsync tool for testing low latency writes": https://tanelpoder.com/posts/using-pg-test-fsync-for-testing-low-latency-writes/

## 1. Why WAL Sync and Clock Measurement Need Dedicated Utilities

PostgreSQL transaction commit latency and query instrumentation accuracy depend directly on two host-level primitives that generic benchmarks often obscure:

1. **Storage flush primitive (`wal_sync_method`)**: Every synchronous commit must force dirty WAL buffers (`XLOG_BLCKSZ`, default 8 kB) onto non-volatile storage. Different kernel flags (`O_DSYNC`, `O_SYNC`) and system calls (`fdatasync`, `fsync`, `fsync_writethrough`) translate to materially different block-layer commands (Forced Unit Access / FUA writes vs. write + volatile cache flush) depending on filesystem, RAID controller, and NVMe/SSD firmware.
2. **Monotonic clock source (`timing_clock_source`)**: `EXPLAIN ANALYZE` and `track_io_timing` invoke the OS clock on every plan-node tuple transition or I/O call. On virtualized hosts where the Time Stamp Counter (TSC) is unavailable and the kernel falls back to `hpet` or `acpi_pm`, per-call timing overhead can exceed 1 microsecond and severely distort execution profiles.

## 2. `pg_test_fsync`: Mechanics, Options, and Interpretation

`pg_test_fsync` writes to a dedicated test file (default `./pg_test_fsync.out`, sized to `DEFAULT_XLOG_SEG_SIZE`) and measures throughput (`ops/sec`) and average latency (`usecs/op`) across WAL-sized writes for each supported `wal_sync_method`.

### Key CLI Flags

- `-f FILENAME` / `--filename=FILENAME`: Must target the exact filesystem and mount options where `pg_wal` resides; testing on `/` when `pg_wal` is on a separate NVMe volume yields invalid results.
- `-s SECS` / `--secs-per-test=SECS`: Seconds per sub-test (default `5`, completing the full suite in under 2 minutes).

### Tested Sync Methods and Block-Layer Trade-offs

| `wal_sync_method`    | Kernel Mechanism                     | Operational Characteristics                                                                                                                         |
| -------------------- | ------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| `open_datasync`      | `open(..., O_DSYNC)`                 | Often maps to a single FUA write on NVMe/SCSI when supported; avoids separate flush syscall overhead, though slower on some filesystems/RAID stacks |
| `fdatasync`          | `write()` + `fdatasync()`            | Default on Linux; flushes data and size-critical metadata without forcing non-essential inode timestamps (`mtime`)                                  |
| `fsync`              | `write()` + `fsync()`                | Flushes data plus all file metadata; frequently slower than `fdatasync` on pre-allocated WAL segments                                               |
| `fsync_writethrough` | `fcntl(F_FULLFSYNC)` / write-through | Platform-specific (macOS/Windows); forces disk write cache flush when standard `fsync` only flushes OS buffers                                      |
| `open_sync`          | `open(..., O_SYNC)`                  | Synchronous data + metadata on every write; typically slower than `open_datasync`                                                                   |

Beyond single 8 kB writes, `pg_test_fsync` also compares two 8 kB writes in one sync vs. two separate syncs and non-sync writes. The reported average sync time in microseconds directly informs `commit_delay` tuning: `commit_delay` should be a fraction of a single WAL sync latency so group-commit batching amortizes flushes without adding gratuitous wait time.

## 3. `pg_test_timing`: Clock Monotonicity and Histogram Analysis

`pg_test_timing` loops tightly over the system clock for `-d DURATION` seconds (default `3`) to verify two properties:

1. **Strict monotonicity**: Confirms that the observed clock never moves backwards. Any backward jump indicates a broken VM clocksource or unsynchronized TSC across vCPUs.
2. **Per-call latency and tail distribution**: Reports average per-loop time in nanoseconds and a log-bucketed histogram (counting `0` separately, then `log2(ns)` buckets, truncated at `-c CUTOFF` default `99.99%` while always printing the maximum observed jump).

### Target Thresholds

- **Healthy host (vDSO + invariant TSC)**: Average per-loop overhead well below `100 ns` (commonly `20-40 ns`), with `>90%` of individual timing calls completing in `< 1 us`.
- **Degraded host (`hpet` / `acpi_pm` / Xen pvclock fallback)**: Per-loop overhead of `500-2000+ ns`. At `1 us` per call, `EXPLAIN ANALYZE` on a 100,000-row scan can inflate observed query time by 2x-5x, and `track_io_timing = on` may add measurable CPU overhead on cache-hit-heavy workloads.
- **PostgreSQL 18+ `timing_clock_source`**: `pg_test_timing` also helps verify whether the fast TSC clock source is available and active by default.

## 4. Operational Caveats and Validation Checklist

1. **Run off-peak on the real `pg_wal` mount**: `pg_test_fsync` saturates storage sync queues; never run it against a production `pg_wal` volume during peak OLTP traffic.
2. **Beware volatile write-back cache illusions**: Unrealistically high `ops/sec` (e.g., `>50,000 ops/sec` on spinning disks or consumer SSDs without power-loss protection) signals a controller or drive ignoring cache-flush barriers, risking silent WAL loss on power failure.
3. **Correlate `pg_test_timing` with `EXPLAIN (ANALYZE, TIMING OFF)`**: On hosts with elevated timing overhead, run `EXPLAIN (ANALYZE, TIMING OFF)` to capture exact row counts (`actual rows`) without per-node clock distortion.
   | `wal_sync_method` | Kernel Mechanism | Operational Characteristics |
   | --- | --- | --- |
   | `open_datasync` | `open(..., O_DSYNC)` | Often maps to a single FUA write on NVMe/SCSI when supported; avoids separate flush syscall overhead, though slower on some filesystems/RAID stacks |
   | `fdatasync` | `write()` + `fdatasync()` | Default on Linux; flushes data and size-critical metadata without forcing non-essential inode timestamps (`mtime`) |
   | `fsync` | `write()` + `fsync()` | Flushes data plus all file metadata; frequently slower than `fdatasync` on pre-allocated WAL segments |
   | `fsync_writethrough` | `fcntl(F_FULLFSYNC)` / write-through | Platform-specific (macOS/Windows); forces disk write cache flush when standard `fsync` only flushes OS buffers |
   | `open_sync` | `open(..., O_SYNC)` | Synchronous data + metadata on every write; typically slower than `open_datasync` |
