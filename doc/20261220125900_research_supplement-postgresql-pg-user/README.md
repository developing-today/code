# Research Supplement: PostgreSQL `pg_user` System View

- **Batch**: `21513-b443` (`offset-producer-seat`)
- **Cells**: `H586-H588` (Track H -- PostgreSQL System Catalogs & Views)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - [PostgreSQL Documentation: `pg_user`](https://www.postgresql.org/docs/current/view-pg-user.html)

## 1. Purpose and Relationship to `pg_shadow`

`pg_user` is a publicly readable system view over `pg_shadow` that exposes database user attributes while blanking out the password column. Unlike `pg_shadow` (which is restricted to superusers because it holds password verifiers), `pg_user` can be queried by ordinary roles for inspection of login-capable users and their privilege flags.

## 2. Key Columns and Semantics

| Column         | Type          | Meaning                                                                     |
| -------------- | ------------- | --------------------------------------------------------------------------- |
| `usesuper`     | `bool`        | Whether the user is a database superuser.                                   |
| `userepl`      | `bool`        | Whether the user can initiate streaming replication and toggle backup mode. |
| `usebypassrls` | `bool`        | Whether the user bypasses all row-level security (RLS) policies.            |
| `passwd`       | `text`        | **Never** the stored password; always reads as `********`.                  |
| `valuntil`     | `timestamptz` | Password expiration timestamp (applies only to password authentication).    |
| `useconfig`    | `text[]`      | Role-level session defaults for run-time configuration variables.           |

## 3. Operational Caveat on `passwd`

Because `pg_user.passwd` always returns the constant literal `********` (and never `NULL` or the actual verifier), audit queries **cannot** use `pg_user.passwd` to distinguish roles that have a password configured from passwordless roles. Auditing password presence or verifier algorithm (e.g., `SCRAM-SHA-256` vs legacy `md5`) requires superuser access to `pg_authid` or `pg_shadow`.

## 4. Verification & Design Takeaways for Spec-Gen

- SQL inspection helpers targeting PostgreSQL security posture should treat `pg_user.passwd` as a redacted placeholder and check `usesuper`, `userepl`, `usebypassrls`, and `valuntil` for privilege and expiration audits.
- Note that `pg_user` exposes login users (matching `pg_shadow`), whereas non-login group roles appear in `pg_roles`.
