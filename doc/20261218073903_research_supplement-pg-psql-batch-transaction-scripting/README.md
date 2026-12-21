# PostgreSQL `psql` -- Non-Interactive Scripting and Transaction Control

- **Track / Cells**: Track H (`H445`, `H446`, `H447`)
- **Batch**: `21513-b337` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.postgresql.org/docs/current/app-psql.html

## 1. Atomic Script Execution (`-1` / `--single-transaction`)

When executing SQL scripts non-interactively via `-f <file>` or `-c <command>`, `psql` normally commits each top-level statement independently unless explicit `BEGIN`/`COMMIT` statements are present.

- Passing `-1` or `--single-transaction` wraps the entire script in a single implicit transaction (`BEGIN` before the first command and `COMMIT` after the last).
- **Critical interaction with `ON_ERROR_STOP`**: Even under `--single-transaction`, if an individual query fails, `psql` continues attempting subsequent queries (which will fail in the aborted transaction block) unless `-v ON_ERROR_STOP=1` is also set. Pairing `-1 -v ON_ERROR_STOP=1` ensures fail-fast atomic rollback and a non-zero exit status on the first SQL error.

## 2. Automation Best Practices

1. Pass `-X` (`--no-psqlrc`) in CI and migration scripts so user-local `~/.psqlrc` settings cannot alter formatting or transaction behavior.
2. Combine `-w` (`--no-password`) with libpq environment variables or `.pgpass` so automated jobs fail immediately rather than hanging on interactive password prompts.
3. Use `-v var=value` with `:'var'` (SQL literal quoting) or `:"var"` (SQL identifier quoting) inside scripts to avoid shell-level SQL injection hazards.
