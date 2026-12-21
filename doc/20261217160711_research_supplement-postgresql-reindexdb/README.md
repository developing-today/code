# PostgreSQL `reindexdb` CLI Reference Supplement

- **Track / Cells**: Track H (`H403`, `H404`, `H405`)
- **Batch**: `21513-b306`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.postgresql.org/docs/current/app-reindexdb.html

## Overview

`reindexdb` is the PostgreSQL command-line wrapper around the SQL `REINDEX` command. It connects to one or more databases on a PostgreSQL server and rebuilds corrupted, bloated, or collation-invalidated indexes without requiring manual per-database SQL scripting.

## Core Execution Modes and Target Scoping

- **Cluster-wide rebuilds (`-a` / `--all`)**: Iterates across all databases in the cluster. To discover the database list, `reindexdb` connects to the database specified by `--maintenance-db` (defaulting to `postgres`, then falling back to `template1` if `postgres` does not exist).
- **Selective target filters**:
  - `-i index` / `--index=index`: Rebuilds a specific index (repeatable).
  - `-t table` / `--table=table`: Rebuilds all indexes on a specific table (repeatable).
  - `-S schema` / `--schema=schema`: Rebuilds all indexes within a schema (repeatable).
  - `-s` / `--system`: Rebuilds system catalog indexes in the target database.
  - `--tablespace=tablespace`: Moves rebuilt indexes into the specified tablespace; the tablespace name is processed as a double-quoted SQL identifier.

## Concurrency and Parallelism

- **Non-blocking rebuilds (`--concurrently`)**: Issues `REINDEX ... CONCURRENTLY`, allowing concurrent reads and writes on the underlying table while indexes are rebuilt. Standard `REINDEX CONCURRENTLY` caveats apply (higher total I/O, longer completion time, and invalid index cleanup if interrupted).
- **Parallel worker pool (`-j njobs` / `--jobs=njobs`)**: Executes multiple `REINDEX` commands concurrently across `njobs` separate database connections.
  - Operators must ensure `njobs` fits comfortably within the server's `max_connections` budget and I/O headroom.
  - Parallel mode (`--jobs`) is incompatible with `--system` (system catalog reindexing runs serially).

## Diagnostics and Connection Flags

- `-e` / `--echo`: Prints the exact SQL commands generated and sent to the server.
- `-v` / `--verbose`: Emits progress details during reindex execution.
- `-q` / `--quiet`: Suppresses routine response messages.
- `-w` / `--no-password`: Never prompts for an interactive password; fails immediately if authentication requires one.
- `-W` / `--password`: Forces an interactive password prompt before connecting.

## Operational Checklist for Automated Maintenance

1. Prefer `--concurrently` on live OLTP tables to avoid `ACCESS EXCLUSIVE` write stalls.
2. Cap `-j` below available IOPS and `max_connections` headroom to avoid saturating storage or connection pools.
3. Combine `-e` with `-v` during dry runs or incident remediation to audit emitted SQL statements and identifier quoting.
4. Inspect `pg_index.indisvalid = false` after any interrupted `--concurrently` run to drop or rebuild leftover invalid indexes.
