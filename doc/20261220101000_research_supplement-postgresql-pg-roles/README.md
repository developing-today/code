# Research Supplement: PostgreSQL -- `pg_roles` System View

- **Batch / Track / Cells**: `21513-b438` / Track H / `H580-H582`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - PostgreSQL Current Documentation, "53.23. `pg_roles`" (`https://www.postgresql.org/docs/current/view-pg-roles.html`)

## 1. Purpose and Security Boundary vs. `pg_authid`

`pg_roles` is a publicly readable system view over the cluster-wide `pg_authid` catalog that exposes metadata for all database roles while redacting credential hashes. Whereas direct reads of `pg_authid` are restricted to superusers (because it stores password verifiers), `pg_roles` replaces `rolpassword` with the literal masked string `********` so non-privileged tools, monitoring queries, and ORMs can safely inspect role attributes.

## 2. Column Schema and Operational Semantics

| Column           | Type          | Meaning                                                                        |
| ---------------- | ------------- | ------------------------------------------------------------------------------ |
| `rolname`        | `name`        | Role name (unique across the cluster)                                          |
| `rolsuper`       | `bool`        | Role holds superuser privileges (bypasses permission checks)                   |
| `rolinherit`     | `bool`        | Role automatically inherits privileges of roles it is a member of              |
| `rolcreaterole`  | `bool`        | Role may create and manage non-superuser roles                                 |
| `rolcreatedb`    | `bool`        | Role may create new databases                                                  |
| `rolcanlogin`    | `bool`        | Role can initiate client sessions (distinguishes login users from group roles) |
| `rolreplication` | `bool`        | Role can open replication connections and create/drop replication slots        |
| `rolconnlimit`   | `int4`        | Maximum concurrent connections for a login role (`-1` means unlimited)         |
| `rolpassword`    | `text`        | Always reads as `********` (redacted; never returns the real hash)             |
| `rolvaliduntil`  | `timestamptz` | Password expiration timestamp (applies only to password auth; `NULL` if none)  |
| `rolbypassrls`   | `bool`        | Role bypasses all Row-Level Security (RLS) policies                            |
| `rolconfig`      | `text[]`      | Role-specific default values for run-time configuration variables (GUCs)       |
| `oid`            | `oid`         | Object identifier referencing `pg_authid.oid`                                  |

## 3. Auditing Patterns and Caveats

- **Privilege Audits**: Checking `rolsuper`, `rolbypassrls`, `rolreplication`, and `rolcreaterole` in `pg_roles` provides a single-query least-privilege audit without requiring superuser credentials.
- **Connection Governance**: Filtering `rolcanlogin = true` with `rolconnlimit = -1` identifies login accounts lacking per-role connection caps.
- **Password Expiry Scope**: `rolvaliduntil` governs only password-based authentication methods; roles authenticating via client certificates, GSSAPI, or peer auth remain unaffected after `rolvaliduntil` passes.

## 4. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URL resolves, and run repository markdown/doc checks if configured.
