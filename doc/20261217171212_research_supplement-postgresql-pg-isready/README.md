# PostgreSQL `pg_isready` Connection Status Utility

- **Track / Cells**: Track H (`H406`, `H407`, `H408`)
- **Batch**: `21513-b308`
- **Issue Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.postgresql.org/docs/current/app-pg-isready.html

## Overview

`pg_isready` is a lightweight CLI wrapper around `libpq`'s `PQping` routine that checks whether a PostgreSQL server is accepting client connections without requiring a full SQL session or executing `SELECT 1`.

## Shell Exit Status Codes

| Exit Code | Meaning                           | Typical Cause                                                                 |
| --------- | --------------------------------- | ----------------------------------------------------------------------------- |
| `0`       | Accepting connections normally    | Server is up and ready for client sessions.                                   |
| `1`       | Rejecting connections             | Server is starting up, recovering, shutting down, or in single-user mode.     |
| `2`       | No response to connection attempt | Host unreachable, port closed, firewall drop, or connection timeout exceeded. |
| `3`       | No attempt was made               | Invalid CLI parameters, malformed connection string, or local resource error. |

## Key Options and Environment Integration

- `-d dbname` / `--dbname=dbname`: Target database name or a full `libpq` connection string. If a connection string is supplied, its parameters override conflicting CLI flags.
- `-h hostname` / `--host=hostname`: Server hostname or, if starting with `/`, the local Unix-domain socket directory.
- `-p port` / `--port=port`: TCP port or Unix-domain socket extension (defaults to `PGPORT`, then compile-time default `5432`).
- `-U username` / `--username=username`: Database role name sent in the startup probe.
- `-t seconds` / `--timeout=seconds`: Maximum wait time before reporting no response (default `3` seconds; `0` disables timeout).
- `-q` / `--quiet`: Suppresses human-readable status output (`host:port - accepting connections`), ideal for shell scripts and container readiness probes.
- **Environment**: Honors standard `libpq` environment variables (`PGHOST`, `PGPORT`, `PGUSER`, `PGDATABASE`, `PGCONNECT_TIMEOUT`) plus `PG_COLOR` (`always`, `auto`, `never`).

## Operational Caveat for Health Checks

`pg_isready` does **not** require a valid username, password, or existing database name to return exit code `0` when the server is accepting connections. However, supplying a nonexistent user or database causes the PostgreSQL server to log a failed connection attempt on every probe -- always pass a valid `-U` and `-d` in high-frequency Kubernetes or systemd readiness probes to avoid log noise.

| Exit Code | Meaning                           | Typical Cause                                                                 |
| --------- | --------------------------------- | ----------------------------------------------------------------------------- |
| `0`       | Accepting connections normally    | Server is up and ready for client sessions.                                   |
| `1`       | Rejecting connections             | Server is starting up, recovering, shutting down, or in single-user mode.     |
| `2`       | No response to connection attempt | Host unreachable, port closed, firewall drop, or connection timeout exceeded. |
| `3`       | No attempt was made               | Invalid CLI parameters, malformed connection string, or local resource error. |
