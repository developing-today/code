# Research Supplement: PostgreSQL -- `pg_group` System View

- **Batch / Seat**: `21513-b452` (`code-producer-seat`)
- **Cells**: `H598-H600` (Track H -- PostgreSQL System Views)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [PostgreSQL Documentation: 53.10. pg_group](https://www.postgresql.org/docs/current/view-pg-group.html)

## 1. Role & Historical Compatibility

`pg_group` is a read-only backwards-compatibility system view that emulates the pre-PostgreSQL 8.1 `pg_group` catalog after users and groups were unified into roles (`pg_authid` and `pg_auth_members`).

- It projects all cluster-wide roles marked with `NOT rolcanlogin`, approximating the set of roles used as groups.
- Because modern PostgreSQL allows login-capable roles to have members as well (and supports role membership options such as `ADMIN`, `INHERIT`, and `SET` in `pg_auth_members`), `pg_group` is an approximation rather than a complete representation of the role membership graph.

## 2. Schema Definition

| Column     | Type    | Reference / Meaning                                                 |
| ---------- | ------- | ------------------------------------------------------------------- |
| `groname`  | `name`  | References `pg_authid.rolname`; name of the group role.             |
| `grosysid` | `oid`   | References `pg_authid.oid`; object identifier of the group role.    |
| `grolist`  | `oid[]` | References `pg_authid.oid`; array of member role OIDs in the group. |

## 3. Operational Caveats & Engineering Takeaways

- Prefer querying `pg_roles` joined with `pg_auth_members` for new tooling so nested memberships, login-capable parent roles, and grant options are captured accurately.
- Maintain thin compatibility views (`pg_group` over unified role catalogs) when deprecating legacy entity splits so older administrative queries continue working without duplicating storage.
