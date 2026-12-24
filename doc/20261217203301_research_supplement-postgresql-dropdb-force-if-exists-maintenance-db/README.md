# PostgreSQL Client Utility: dropdb (--force, --if-exists, --maintenance-db)

- **Track / Cells**: Track H (`H415`-`H417`)
- **Batch**: `21513-b315` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://www.postgresql.org/docs/current/app-dropdb.html>
- **Companion Source**: <https://www.postgresql.org/docs/current/sql-dropdatabase.html>

## 1. Purpose and Privilege Model

`dropdb` is a PostgreSQL client CLI wrapper around the SQL `DROP DATABASE` command (`dropdb [connection-option...] [option...] dbname`):

- **Privilege requirement**: The executing role must be either a database superuser or the owner of the target database.
- **SQL equivalence**: There is no behavioral difference between removing a database via `dropdb` and issuing `DROP DATABASE` directly over a SQL session; the server must be running at the target host.

## 2. Core CLI Flags and Safety Controls

Key operational flags documented in PostgreSQL `dropdb`:

1. **`-f` / `--force`**: Attempts to terminate all active client connections to the target database before dropping it (mapping to `DROP DATABASE ... WITH (FORCE)`). Without `--force`, `DROP DATABASE` fails if other sessions remain connected.
2. **`--if-exists`**: Suppresses an error when the target database does not exist, emitting a notice instead (idempotent teardown in scripts and CI pipelines).
3. **`-i` / `--interactive`**: Prompts for explicit confirmation (`Database "<name>" will be permanently deleted. Are you sure? (y/n)`) before issuing the destructive command.
4. **`-e` / `--echo`**: Prints the generated SQL statements sent to the server, useful for auditing generated `DROP DATABASE` syntax.
5. **`--maintenance-db=dbname`**: Names the database `dropdb` connects to in order to drop the target database. If omitted, `dropdb` defaults to `postgres`; if `postgres` does not exist or is itself the database being dropped, it falls back to `template1`. This argument may also be a libpq connection string, whose parameters override conflicting CLI connection flags.

## 3. Connection Parameters and Batch Execution

- **Host and transport**: `-h` / `--host` accepts a hostname or a directory path starting with `/` for Unix domain sockets; `-p` / `--port` sets the TCP port or Unix socket extension; `-U` / `--username` sets the connecting role.
- **Non-interactive automation**: `-w` / `--no-password` disables interactive password prompts so batch scripts fail fast if `.pgpass` or another authentication mechanism is unavailable, whereas `-W` / `--password` forces an immediate prompt to avoid an extra round-trip connection attempt.
- **Environment defaults**: Honors standard libpq environment variables (`PGHOST`, `PGPORT`, `PGUSER`, and `PG_COLOR` with values `always`, `auto`, or `never`).

## 4. Relevance to Spec-Gen and CLI Contract Testing

CLI wrapper specifications for database teardown utilities should model:

- Maintenance-DB fallback logic (`postgres` -> `template1` when dropping `postgres` itself).
- Non-interactive safety invariants (`--no-password` without `--interactive`, `--if-exists` idempotency, and explicit `--force` opt-in for terminating active sessions).
- Connection-string precedence when `--maintenance-db` carries overriding host/port/user parameters.
