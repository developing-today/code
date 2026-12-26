# Research Supplement: PostgreSQL `pg_hba.conf` Client Authentication (H499-H501)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b378` / `H499-H501` (Track H)
- **Primary Sources**:
  - PostgreSQL Documentation, _Chapter 20.1: The `pg_hba.conf` File_: https://www.postgresql.org/docs/current/auth-pg-hba-conf.html

## 1. Record Format and Connection Types

Host-based authentication in PostgreSQL is controlled by `pg_hba.conf`, evaluated top-to-bottom on a first-match basis. Each record specifies connection type, target database(s), role/user(s), client address (for TCP/IP records), authentication method, and optional method-specific `auth-options`:

- `local database user auth-method [auth-options]`: Matches Unix-domain socket connections.
- `host database user address auth-method [auth-options]`: Matches TCP/IP connections (both encrypted and unencrypted).
- `hostssl` / `hostnossl`: Matches TCP/IP connections made **only** with SSL/TLS (`hostssl`) or **without** SSL/TLS (`hostnossl`).
- `hostgssenc` / `hostnogssenc`: Matches TCP/IP connections made **only** with GSSAPI encryption (`hostgssenc`) or **without** GSSAPI encryption (`hostnogssenc`).

Modular configuration is supported via `include` and `include_dir` directives so teams can split authentication policies across managed drop-in files without editing a monolithic file.

## 2. Diagnostic Inspection via `pg_hba_file_rules`

The built-in system view `pg_hba_file_rules` parses the current `pg_hba.conf` file on disk and surfaces each rule's line number, parsed fields, and any syntax or load error. Operators can query `pg_hba_file_rules` to pre-test edits before reloading (`pg_reload_conf()`) or to diagnose why a reload did not take effect.

## 3. Architecture and Verification Notes

- Place explicit `hostssl` rules with `scram-sha-256` or mutual TLS (`cert`) ahead of any fallback `hostnossl ... reject` rules so plaintext TCP authentication is never silently accepted.
- Always inspect `SELECT * FROM pg_hba_file_rules WHERE error IS NOT NULL;` after editing `pg_hba.conf` or `include_dir` fragments and before signaling a reload.
  - PostgreSQL Documentation, _Chapter 20.1: The `pg_hba.conf` File_: https://www.postgresql.org/docs/current/auth-pg-hba-conf.html
