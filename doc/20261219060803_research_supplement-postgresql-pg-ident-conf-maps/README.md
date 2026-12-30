# Research Supplement: PostgreSQL User Name Maps (`pg_ident.conf`) (H505-H507)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b382` / `H505-H507` (Track H)
- **Primary Sources**:
  - PostgreSQL Documentation, _Section 20.2: User Name Maps_: https://www.postgresql.org/docs/current/auth-username-maps.html
  - PostgreSQL Documentation, _Section 20.1: The `pg_hba.conf` File_: https://www.postgresql.org/docs/current/auth-pg-hba-conf.html

## 1. Purpose and Integration with `pg_hba.conf`

When using external authentication methods that supply an external or operating-system user name (`peer`, `ident`, `gss`, `sspi`, `cert`, etc.), PostgreSQL defaults to requiring the external user name to match the requested database role identically. `pg_ident.conf` decouples external identities from PostgreSQL roles via named maps referenced in `pg_hba.conf` with `map=map-name`.

Each record in `pg_ident.conf` has three fields:

```text
map-name   system-username   pg-username
```

- Multiple lines may share the same `map-name` to allow one OS user to log in as multiple roles or several OS users to share a single database role.
- Comments (`#`), line continuations (`\`), and `include` directives follow the same syntax rules as `pg_hba.conf`.
- `pg_ident.conf` is loaded at startup and reloaded on `SIGHUP` (`pg_ctl reload` or `SELECT pg_reload_conf();`).

## 2. Regular Expression Matching and Security Pitfalls

- **Leading Slash (`/`)**: Prefixing `system-username` or `pg-username` with `/` treats the remainder as a regular expression.
- **Capture Restriction**: When `pg-username` itself starts with `/`, backreference substitution (`\1`) from `system-username` is **not** permitted.
- **Anchoring Requirement**: Because PostgreSQL regular expressions match substrings by default, unanchored patterns (such as `/admin`) inadvertently match any external identity containing that substring. Always anchor full-identity regexes with `^` and `$`.

## 3. Architecture and Verification Notes

- Audit every regex entry in `pg_ident.conf` for explicit `^...$` anchors so external usernames cannot bypass role boundaries via substring collisions.
- Keep environment-specific maps modular via `include` directives and reload via `pg_reload_conf()` without restarting active database connections.
  - PostgreSQL Documentation, _Section 20.2: User Name Maps_: https://www.postgresql.org/docs/current/auth-username-maps.html
  - PostgreSQL Documentation, _Section 20.1: The `pg_hba.conf` File_: https://www.postgresql.org/docs/current/auth-pg-hba-conf.html
