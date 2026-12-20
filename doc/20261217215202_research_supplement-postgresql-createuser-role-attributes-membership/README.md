# PostgreSQL Client Utility: createuser (Role Attributes, Membership, and Privilege Defaults)

- **Track / Cells**: Track H (`H418`-`H420`)
- **Batch**: `21513-b317` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://www.postgresql.org/docs/current/app-createuser.html>
- **Companion Source**: <https://www.postgresql.org/docs/current/sql-createrole.html>

## 1. Purpose and SQL Equivalence

`createuser` is PostgreSQL's client CLI wrapper around `CREATE ROLE` (`createuser [connection-option...] [option...] [username]`):

- **Default `LOGIN` behavior**: Unlike raw `CREATE ROLE` (which defaults to `NOLOGIN`), `createuser` mirrors `CREATE USER` by enabling `LOGIN` unless explicitly disabled, while defaulting all elevated privileges (`SUPERUSER`, `CREATEDB`, `CREATEROLE`, `REPLICATION`, `BYPASSRLS`) to off.
- **Encrypted password transport**: When setting a password interactively via `createuser`, the client encrypts the password before transmitting it to the server (avoiding cleartext password exposure in SQL logs or shell history).

## 2. Privilege, Membership, and Resource-Limit Flags

Key options documented in PostgreSQL `createuser` and `CREATE ROLE`:

1. **Privilege grants**:
   - `-d` / `--createdb` vs. `-D` / `--no-createdb` (default): Allow creating databases.
   - `-s` / `--superuser` vs. `-S` / `--no-superuser` (default): Full superuser override (only a superuser may grant this).
   - `-r` / `--createrole` vs. `-R` / `--no-createrole` (default): Permit creating, altering, and dropping other roles.
   - `--replication` / `--no-replication` (default): Permit physical/logical replication connections and replication slot management.
   - `--bypassrls` / `--no-bypassrls` (default): Bypass row-level security policies.
2. **Role membership and inheritance**:
   - `-g role` / `--member-of=role` (repeatable; replaces deprecated `--role`): Adds the new role as a member of existing group roles (`IN ROLE`).
   - `-a role` / `--with-admin=role` (repeatable): Grants an existing role membership in the new role with `ADMIN OPTION`.
   - `-i` / `--inherit` (default) vs. `-I` / `--no-inherit`: Controls automatic inheritance of privileges from roles the new role belongs to.
3. **Operational controls**:
   - `-c number` / `--connection-limit=number`: Caps concurrent connections for the role (default: unlimited).
   - `--interactive`: Prompts interactively for role name (if omitted) and key privileges (`superuser`, `createdb`, `createrole`).
   - `-e` / `--echo`: Prints the exact `CREATE ROLE` statement sent to the server.

## 3. Connection Handling and Automation

- **Uniqueness**: The new `username` must differ from every existing role in the PostgreSQL cluster (roles are cluster-wide, not per-database).
- **libpq integration**: Supports standard connection options (`-h`, `-p`, `-U`, `-w`/`--no-password`, `-W`/`--password`) and environment variables (`PGHOST`, `PGPORT`, `PGUSER`, `PG_COLOR`).

## 4. Relevance to Spec-Gen and Least-Privilege Provisioning

Role-provisioning specifications and CLI contract tests should verify:

- Safe least-privilege defaults (`NOSUPERUSER`, `NOCREATEDB`, `NOCREATEROLE`, `NOREPLICATION`, `NOBYPASSRLS`, `INHERIT`).
- Repeatable `-g` (`--member-of`) and `-a` (`--with-admin`) flag accumulation without silently overwriting earlier flags.
- Explicit `--connection-limit` bounds and non-interactive automation checks (avoiding `--interactive` in CI/provisioning scripts).
