# Research Supplement: PostgreSQL `pg_checksums`

- **Batch**: `21513-b274`
- **Track / Cells**: Track H (`H361`-`H363`)
- **Epic / Story**: Refs #21513, Refs #18437, Refs #20785
- **Scope**: Docs-only additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Offline Execution Preconditions

`pg_checksums` enables, disables, or verifies data-page checksums in a PostgreSQL cluster data directory (`-D` / `--pgdata` or `PGDATA`).

**Mandatory Preconditions**:

1. **Clean Shutdown**: The PostgreSQL server must be cleanly shut down before running `pg_checksums`. Running against a live or crashed cluster is rejected to prevent torn reads or race conditions against shared buffers.
2. **Major Version Match**: `pg_checksums` must match the PostgreSQL major version of the target data directory.

## 2. Operating Modes and Key Flags

| Flag                          | Mode / Behavior                                                                                                             | I/O Profile                                                      |
| ----------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------- |
| `-c`, `--check` (default)     | Verifies checksums across all relation files in the cluster.                                                                | Read-only full scan of data files                                |
| `-e`, `--enable`              | Computes and writes page checksums in-place across all relation blocks, then updates `pg_control`.                          | Full read/write rewrite + durable sync                           |
| `-d`, `--disable`             | Disables checksums by updating `pg_control` only.                                                                           | Metadata-only update (fast)                                      |
| `-f`, `--filenode=FILENODE`   | Restricts `--check` verification to a single relation filenode.                                                             | Targeted relation scan                                           |
| `-P`, `--progress`            | Reports periodic progress metrics during long scans/rewrites.                                                               | Negligible                                                       |
| `-v`, `--verbose`             | Logs every checked file path.                                                                                               | Console/log overhead                                             |
| `-N`, `--no-sync`             | Skips waiting for modified files to be flushed safely to disk (no effect with `--check`; unsafe for production enablement). | Faster but crash-unsafe                                          |
| `--sync-method=fsync\|syncfs` | Selects per-file `fsync` (default) or filesystem-wide `syncfs` durability barrier.                                          | Significant speedup on Linux for large file counts with `syncfs` |

## 3. Crash Safety, Replication, and Failure Recovery

- **Abort / Kill Safety**: If `pg_checksums --enable` or `--disable` is aborted or killed before completion, the cluster's checksum state in `pg_control` remains unchanged, allowing the operator to safely re-run the command later.
- **Replicated Topologies**: Checksum state is not propagated by streaming replication alone when toggled offline via `pg_checksums`. In a primary/standby cluster, every node must be cleanly stopped and updated with `pg_checksums` before restarting replication.
- **Emergency Recovery Bypass**: When data corruption is detected during runtime reads, PostgreSQL reports checksum failures; operators performing emergency data extraction can temporarily set `ignore_checksum_failure = on` to dump salvageable rows from damaged relations.

## 4. Operational Checklist

- Schedule maintenance downtime proportional to total cluster size and storage write throughput when enabling checksums on existing clusters.
- Prefer `--sync-method=syncfs` on Linux systems with many small relation files when `syncfs` is supported, and never use `--no-sync` on production clusters.
- Pair offline `pg_checksums --check` on restored backups or stopped standbys with `pg_verifybackup` for end-to-end backup integrity verification.

## 5. Primary Sources

- [PostgreSQL Documentation: pg_checksums](https://www.postgresql.org/docs/current/app-pgchecksums.html)
- [PostgreSQL Documentation: Data Checksums](https://www.postgresql.org/docs/current/checksums.html)
