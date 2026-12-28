# Research Supplement: PostgreSQL `pg_hba_file_rules` System View

- **Batch**: `21513-b389` (Track H, cells `H514-H516`)
- **Primary Sources**:
  - PostgreSQL Documentation, Section 53.11 `pg_hba_file_rules`: <https://www.postgresql.org/docs/current/view-pg-hba-file-rules.html>
  - PostgreSQL Documentation, Section 20.1 `The pg_hba.conf File`: <https://www.postgresql.org/docs/current/auth-pg-hba-conf.html>

## 1. Purpose and On-Disk Evaluation

`pg_hba_file_rules` is a read-only PostgreSQL system view (accessible only to superusers by default) that parses and summarizes every non-empty, non-comment line in `pg_hba.conf` (and included files via `include` / `include_if_exists`). Crucially, it reads the **current on-disk file contents** rather than the server's last-loaded in-memory ruleset, making it ideal for pre-testing edits before issuing `pg_ctl reload` or `SELECT pg_reload_conf()`.

## 2. Schema and Error Reporting

Each row exposes twelve columns:

| Column        | Type     | Semantics                                                                                |
| ------------- | -------- | ---------------------------------------------------------------------------------------- |
| `rule_number` | `int4`   | Sequential evaluation order for valid rules, or `NULL` if the line failed to parse.      |
| `file_name`   | `text`   | File containing the rule.                                                                |
| `line_number` | `int4`   | Line number within `file_name`.                                                          |
| `type`        | `text`   | Connection type (`local`, `host`, `hostssl`, `hostnossl`, `hostgssenc`, `hostnogssenc`). |
| `database`    | `text[]` | Target database name(s) or `all`.                                                        |
| `user_name`   | `text[]` | Target user/group name(s) or `all`.                                                      |
| `address`     | `text`   | Hostname, IP address, `all`, `samehost`, `samenet`, or `NULL` for `local`.               |
| `netmask`     | `text`   | IP address mask, or `NULL` when not applicable.                                          |
| `auth_method` | `text`   | Configured authentication method.                                                        |
| `options`     | `text[]` | Method-specific options, if any.                                                         |
| `error`       | `text`   | Non-null diagnostic message explaining why the line could not be processed.              |

When a line contains a syntax or semantic error, `pg_hba_file_rules` emits a row with `rule_number = NULL`, `line_number`, and a descriptive `error` message so administrators can detect and fix broken rules before reloading authentication policy.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the PostgreSQL documentation URLs resolve.

| Column        | Type     | Semantics                                                                                |
| ------------- | -------- | ---------------------------------------------------------------------------------------- |
| `rule_number` | `int4`   | Sequential evaluation order for valid rules, or `NULL` if the line failed to parse.      |
| `file_name`   | `text`   | File containing the rule.                                                                |
| `line_number` | `int4`   | Line number within `file_name`.                                                          |
| `type`        | `text`   | Connection type (`local`, `host`, `hostssl`, `hostnossl`, `hostgssenc`, `hostnogssenc`). |
| `database`    | `text[]` | Target database name(s) or `all`.                                                        |
| `user_name`   | `text[]` | Target user/group name(s) or `all`.                                                      |
| `address`     | `text`   | Hostname, IP address, `all`, `samehost`, `samenet`, or `NULL` for `local`.               |
| `netmask`     | `text`   | IP address mask, or `NULL` when not applicable.                                          |
| `auth_method` | `text`   | Configured authentication method.                                                        |
| `options`     | `text[]` | Method-specific options, if any.                                                         |
| `error`       | `text`   | Non-null diagnostic message explaining why the line could not be processed.              |
