# Research Supplement: PostgreSQL System View -- `pg_shadow`

- **Batch / Track**: `21513-b450` / Track H (`H595-H597`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _PostgreSQL Documentation -- `pg_shadow`_, `https://www.postgresql.org/docs/current/view-pg-shadow.html`

## 1. Purpose and Access Boundary

The `pg_shadow` system view exposes properties of all roles in `pg_authid` that are marked with `rolcanlogin = true` (login-capable database users).

- **Restricted Readability**: Unlike `pg_user` -- which is a publicly readable view layered over `pg_shadow` that masks out the password column -- `pg_shadow` contains encrypted password hashes and therefore must not be readable by the public (readable only by superusers by default).
- **Backward-Compatibility Role**: Retained for compatibility with older PostgreSQL tools; modern catalogs unify users and groups in `pg_authid` / `pg_roles`.

## 2. Column Schema

| Column         | Type          | Description                                                     |
| :------------- | :------------ | :-------------------------------------------------------------- |
| `usename`      | `name`        | User name (references `pg_authid.rolname`)                      |
| `usesysid`     | `oid`         | Role OID (references `pg_authid.oid`)                           |
| `usecreatedb`  | `bool`        | User can create databases                                       |
| `usesuper`     | `bool`        | User is a superuser                                             |
| `userepl`      | `bool`        | User can initiate streaming replication and manage backup mode  |
| `usebypassrls` | `bool`        | User bypasses every row-level security (RLS) policy             |
| `passwd`       | `text`        | Encrypted password (`NULL` if none; see `pg_authid` for format) |
| `valuntil`     | `timestamptz` | Password expiration timestamp (applies only to password auth)   |
| `useconfig`    | `text[]`      | Session defaults for run-time configuration variables           |

## 3. Security and Auditing Relevance

- **Least-Privilege Monitoring**: Operational scripts checking `valuntil`, `usebypassrls`, or `userepl` should query `pg_roles` or `pg_user` rather than `pg_shadow` so monitoring accounts never require superuser privileges or access to `passwd` hashes.
- **Credential Hygiene**: Superuser audits against `pg_shadow` can verify that no legacy `md5` hashes remain when migrating clusters to `scram-sha-256`, while keeping raw hash values out of logs and telemetry.
