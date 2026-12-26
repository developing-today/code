# PostgreSQL 18 Asynchronous I/O (`io_method`, I/O Workers, and `pg_aios`)

- **Batch**: `21513-b245` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H322`-`H324`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Architecture Shift from Read Streams to True AIO

Building on PostgreSQL 17's internal read-stream APIs (which relied on synchronous reads plus advisory `posix_fadvise()` hints to the OS page cache), PostgreSQL 18 introduces an Asynchronous I/O (AIO) subsystem for read operations (writes remain synchronous in PG 18). Backends can now submit multiple read requests directly into PostgreSQL `shared_buffers` concurrently, overlapping disk I/O with query execution.

## 2. The Three `io_method` Modes

`io_method` is a `postmaster`-context parameter (requires a server restart):

| `io_method`        | Mechanism                                                                                                                                   | Availability & Trade-Offs                                                                                  |
| ------------------ | ------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `worker` (default) | Backends enqueue read requests in shared memory; a pool of dedicated `io worker` background processes performs reads into `shared_buffers`. | Portable across all supported OS platforms; pool size tuned via `io_workers` (`sighup`, default `3`).      |
| `io_uring`         | Submits reads directly to the Linux kernel via shared `io_uring` submission/completion rings without hopping through I/O worker processes.  | Linux only; requires `--with-liburing` build and a kernel/container policy permitting `io_uring` syscalls. |
| `sync`             | Executes reads synchronously via the new AIO code paths without starting I/O workers.                                                       | Baseline for A/B benchmarking and fallback if AIO issues are suspected.                                    |

## 3. Tuning Parameters and Live Observability (`pg_aios`)

Key companion parameters in `pg_settings`:

- **`io_workers`** (`sighup`, default `3`): Number of background I/O worker processes when `io_method = worker`.
- **`io_max_concurrency`** (`postmaster`, boot default `-1` auto-derived from `shared_buffers` and max processes): Maximum simultaneous in-flight I/Os per process.
- **`effective_io_concurrency`** / **`maintenance_io_concurrency`** (`user`, default `16`): Target concurrent I/O depth for query and maintenance read streams.
- **`io_combine_limit`** (`user`, default `16` x 8kB) clamped by **`io_max_combine_limit`** (`postmaster`): Upper bound on combined adjacent block reads.

PostgreSQL 18 adds the `pg_aios` system view to inspect in-flight asynchronous I/O handles, alongside `pg_stat_activity` (`backend_type = 'io worker'`) and new byte-oriented columns (such as `read_bytes`) in `pg_stat_io`:

```sql
SELECT * FROM pg_aios;
SELECT pid, state, wait_event_type, wait_event
FROM pg_stat_activity
WHERE backend_type = 'io worker';
```

## 4. Sources

- PostgreSQL 18 Async I/O (`io_method` and `pg_aios`): https://chat2db.ai/resources/blog/postgres-18-async-io
- pganalyze -- Waiting for Postgres 18: Accelerating Disk Reads with Asynchronous I/O: https://pganalyze.com/blog/postgres-18-async-io
- Aiven -- Exploring Why PostgreSQL 18 Put Asynchronous I/O in Your Database: https://aiven.io/blog/exploring-why-postgresql-18-put-asynchronous-io-in-your-database
  | `io_method` | Mechanism | Availability & Trade-Offs |
  | --- | --- | --- |
  | `worker` (default) | Backends enqueue read requests in shared memory; a pool of dedicated `io worker` background processes performs reads into `shared_buffers`. | Portable across all supported OS platforms; pool size tuned via `io_workers` (`sighup`, default `3`). |
  | `io_uring` | Submits reads directly to the Linux kernel via shared `io_uring` submission/completion rings without hopping through I/O worker processes. | Linux only; requires `--with-liburing` build and a kernel/container policy permitting `io_uring` syscalls. |
  | `sync` | Executes reads synchronously via the new AIO code paths without starting I/O workers. | Baseline for A/B benchmarking and fallback if AIO issues are suspected. |
