# PostgreSQL clusterdb: CLI Options, Table Targeting, and Maintenance Database Semantics

- **Batch**: `21513-b310` (`Track H`, cells `H409`-`H411`)
- **Primary Source**: https://www.postgresql.org/docs/current/app-clusterdb.html
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Execution Model

`clusterdb` is a PostgreSQL client utility that wraps the SQL `CLUSTER` command. It physically reorders table data on disk according to an index that was previously used to cluster each table. Tables that have never been clustered with an explicit SQL `CLUSTER table USING index` command are unaffected by `clusterdb`.

## 2. Database and Table Selection

- **`-a`, `--all`**: Clusters all databases in the PostgreSQL cluster.
- **`--maintenance-db=dbname`**: Specifies the database `clusterdb` connects to initially when `-a`/`--all` is used to discover the list of databases. If omitted, `clusterdb` attempts `postgres` first and falls back to `template1`. If the value is a libpq connection string, parameters specified in that string override conflicting CLI flags, and non-`dbname` parameters are reused when connecting to each target database.
- **`-d dbname`, `--dbname=dbname`**: Targets a single database (or accepts a libpq connection string). When omitted, the database name is read from `PGDATABASE`, or falls back to the connecting username if `PGDATABASE` is unset.
- **`-t table`, `--table=table`**: Clusters only the named table. This option may be repeated multiple times on the command line to recluster a specific set of tables in one invocation.

## 3. Output, Connection, and Non-Interactive Flags

- **`-e`, `--echo`**: Echoes the SQL `CLUSTER` commands generated and sent to the server.
- **`-v`, `--verbose`**: Enables verbose progress output during clustering.
- **`-q`, `--quiet`**: Suppresses progress messages.
- **`-h host`, `--host=host`**: Specifies the server hostname or Unix-domain socket directory.
- **`-w`, `--no-password`**: Never issues a password prompt. In non-interactive batch scripts, if authentication requires a password that is not supplied via `.pgpass` or environment configuration, the connection attempt fails cleanly instead of blocking on stdin.
- **`-W`, `--password`**: Forces `clusterdb` to prompt for a password before connecting.
- **Environment Variables**: Honors standard `libpq` environment variables (`PGDATABASE`, `PGHOST`, `PGPORT`, `PGUSER`, and related connection defaults).

## 4. Operational Invariants for Spec-Gen Tooling

- Always pass `-w` (`--no-password`) in automated cron or CI wrappers around `clusterdb` so missing authentication fails deterministically rather than hanging.
- Remember that SQL `CLUSTER` acquires an `ACCESS EXCLUSIVE` lock on each table being rewritten; target explicit tables with repeatable `-t` flags during maintenance windows rather than running `-a` blindly on latency-sensitive production instances.
