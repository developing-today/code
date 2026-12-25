# Research Supplement: PostgreSQL `libpq` Password File (`.pgpass`)

- Track: Track H (`H508-H510`)
- Batch: `21513-b384`
- Primary Source: PostgreSQL Official Documentation, Section 32.16, _The Password File_ (`libpq-pgpass.html`).
- Reference URL: https://www.postgresql.org/docs/current/libpq-pgpass.html

## 1. Purpose and Security Role

The client-side `.pgpass` file allows `libpq`-based clients (`psql`, `pg_dump`, `pg_restore`, and drivers linked against `libpq`) to supply passwords automatically when a server requires password authentication, avoiding hardcoded credentials in connection strings or the discouraged `PGPASSWORD` environment variable (which can be exposed to other local users via process listings on some operating systems).

## 2. File Location, Precedence, and Syntax

- **Default Path**: `~/.pgpass` on Unix-like systems.
- **Override Mechanisms**: Set the `PGPASSFILE` environment variable or the `passfile` connection parameter. Note that `libpq` does not perform shell tilde (`~`) or `${HOME}` expansion inside `passfile` or `pg_service.conf`; always pass an explicit absolute path when overriding.
- **Line Format**: Each non-comment line uses five colon-separated fields:

```text
hostname:port:database:username:password
```

- Lines beginning with `#` are treated as comments. Wildcards (`*`) may match fields, and the first matching entry is used.

## 3. Permission Enforcement

- **Unix-Like Systems**: Permissions on `.pgpass` must disallow any access to group or world (e.g., `chmod 0600 ~/.pgpass`). If permissions are less strict than `0600`, `libpq` silently ignores the file rather than using potentially world-readable credentials.
- **Microsoft Windows**: `libpq` assumes the file resides in a user-protected directory and performs no POSIX-style permission-bit check.
- Primary Source: PostgreSQL Official Documentation, Section 32.16, *The Password File* (`libpq-pgpass.html`).
