# PostgreSQL `pg_policy` System Catalog Research Supplement

- Story: `developing-today/code#21513` (Track H, cells `H784-H786`; parent `#18437`, epic `#20785`)
- Primary Source: PostgreSQL Documentation, System Catalog `pg_policy` (`https://www.postgresql.org/docs/current/catalog-pg-policy.html`)
- Supporting References: Row Security Policies (`https://www.postgresql.org/docs/current/ddl-rowsecurity.html`), `pg_policies` system view (`https://www.postgresql.org/docs/current/view-pg-policies.html`)

## 1. Catalog Role

`pg_catalog.pg_policy` stores every **Row-Level Security (RLS)** policy created via `CREATE POLICY` on tables in a PostgreSQL database. Note that rows in `pg_policy` only take effect on a table `t` when `pg_class.relrowsecurity = true` (`ALTER TABLE t ENABLE ROW LEVEL SECURITY`). If RLS is enabled on a table that has **zero** rows in `pg_policy`, PostgreSQL applies a **default-deny** policy for all non-bypassing roles.

## 2. Schema and Column Semantics

| Column          | Type           | References      | Description                                                                                             |
| --------------- | -------------- | --------------- | ------------------------------------------------------------------------------------------------------- |
| `oid`           | `oid`          | --              | Row identifier                                                                                          |
| `polname`       | `name`         | --              | Policy name (unique per `polrelid`)                                                                     |
| `polrelid`      | `oid`          | `pg_class.oid`  | Table to which the policy applies                                                                       |
| `polcmd`        | `char`         | --              | Command scope: `'r'` (`SELECT`), `'a'` (`INSERT`), `'w'` (`UPDATE`), `'d'` (`DELETE`), or `'*'` (`ALL`) |
| `polpermissive` | `bool`         | --              | `true` for `PERMISSIVE` (OR-combined); `false` for `RESTRICTIVE` (AND-combined)                         |
| `polroles`      | `oid[]`        | `pg_authid.oid` | Array of role OIDs to which the policy applies (`{0}` represents `PUBLIC`)                              |
| `polqual`       | `pg_node_tree` | --              | Parsed `USING` expression tree filtering visible/existing rows                                          |
| `polwithcheck`  | `pg_node_tree` | --              | Parsed `WITH CHECK` expression tree validating newly inserted/updated rows                              |

Unique index invariants:

- `pg_policy_oid_index` on `(oid)`
- `pg_policy_polrelid_polname_index` on `(polrelid, polname)`

## 3. Permissive vs. Restrictive Policy Composition

When multiple policies in `pg_policy` match the current role and command:

1. All matching **`PERMISSIVE`** (`polpermissive = true`) policies are combined with logical **`OR`**.
2. All matching **`RESTRICTIVE`** (`polpermissive = false`) policies are combined with logical **`AND`**.
3. The final predicate is: `(permissive_1 OR permissive_2 OR ...) AND (restrictive_1 AND restrictive_2 AND ...)`.

Critical invariant: **At least one permissive policy must exist** for any row to pass; restrictive policies alone can never grant access (they only further narrow rows permitted by permissive policies).

## 4. `BYPASSRLS`, Table Owners, and `FORCE ROW LEVEL SECURITY`

- **Superusers** and roles with the `BYPASSRLS` attribute bypass all `pg_policy` predicates unless `SET row_security = off` triggers an error for non-bypassing roles.
- **Table Owners** bypass RLS by default (`pg_class.relforcerowsecurity = false`)! If an application connects as the schema/table owner, `pg_policy` rules are silently skipped unless `ALTER TABLE t FORCE ROW LEVEL SECURITY` is executed (setting `relforcerowsecurity = true`).

## 5. Audit Introspection Query

```sql
SELECT
    c.relname AS table_name,
    c.relrowsecurity AS rls_enabled,
    c.relforcerowsecurity AS rls_forced,
    p.polname,
    p.polcmd,
    p.polpermissive,
    pg_get_expr(p.polqual, p.polrelid) AS using_expr,
    pg_get_expr(p.polwithcheck, p.polrelid) AS check_expr
FROM pg_catalog.pg_policy p
JOIN pg_catalog.pg_class c ON c.oid = p.polrelid
ORDER BY c.relname, p.polname;
```

## 6. Relevance to `developing-today/code`

For multi-tenant PostgreSQL tables in `id`/`atlas`: (1) never run application queries as a `SUPERUSER`, `BYPASSRLS`, or unforced table-owner role, (2) pair tenant-isolation `RESTRICTIVE` policies with explicit `PERMISSIVE` role policies, and (3) audit `pg_policy` + `pg_class.relrowsecurity`/`relforcerowsecurity` in CI schema checks.
