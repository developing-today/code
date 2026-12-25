# Research Supplement: PostgreSQL Connection Service File (`pg_service.conf`) (H502-H504)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b380` / `H502-H504` (Track H)
- **Primary Sources**:
  - PostgreSQL Documentation, _Section 32.17: The Connection Service File_: https://www.postgresql.org/docs/current/libpq-pgservice.html
  - PostgreSQL Documentation, _Section 32.15: Environment Variables_: https://www.postgresql.org/docs/current/libpq-envars.html

## 1. File Format and Lookup Locations

`libpq` supports named connection profiles via an INI-style connection service file where each `[servicename]` header groups standard `libpq` connection parameters (`host`, `port`, `user`, `dbname`, `sslmode`, etc.):

- **Per-User Service File**: Defaults to `~/.pg_service.conf` on Unix/macOS (`%APPDATA%\postgresql\.pg_service.conf` on Windows). Override the full file path with `PGSERVICEFILE`.
- **System-Wide Service File**: Named `pg_service.conf` in the installation's `etc` directory (discoverable via `pg_config --sysconfdir`). Override the directory (not the filename) with `PGSYSCONFDIR`.
- **User-Over-System Precedence**: If the same service name appears in both the per-user and system-wide files, the per-user entry wins. A sample template ships at `share/pg_service.conf.sample`.

## 2. Parameter Resolution Precedence

A service profile is selected either inline (`service=mydb` in a connection string / URI) or via the `PGSERVICE` environment variable. `libpq` merges parameters in strict precedence order:

1. Explicit parameters in the connection string (highest precedence; e.g., `service=mydb port=5434` overrides `port` from `[mydb]`).
2. Parameters defined in the matched `pg_service.conf` section (overrides `PGHOST`, `PGPORT`, `PGUSER`, etc.).
3. Individual `PG*` environment variables (`PGHOST`, `PGSSLMODE`, `PGCHANNELBINDING`, etc.).
4. Built-in `libpq` defaults (lowest precedence).

## 3. Architecture and Verification Notes

- Do not store plaintext database passwords in `pg_service.conf` or `PGPASSWORD` (which can leak via `ps` on some OSes); keep credentials in a `0600` `.pgpass` file (`PGPASSFILE`) or use TLS client certificates / SCRAM / GSSAPI.
- Using `service=<name>` lets operators rotate hosts, ports, and `sslmode=verify-full` policies across `psql`, `pg_dump`, and `libpq`-backed services without modifying application connection strings.
  - PostgreSQL Documentation, *Section 32.17: The Connection Service File*: https://www.postgresql.org/docs/current/libpq-pgservice.html
  - PostgreSQL Documentation, *Section 32.15: Environment Variables*: https://www.postgresql.org/docs/current/libpq-envars.html
