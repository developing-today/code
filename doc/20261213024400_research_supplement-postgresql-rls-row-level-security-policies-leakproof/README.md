# Research Supplement: PostgreSQL Row-Level Security (RLS) Policies & `LEAKPROOF` Semantics

- **Batch**: `21513-b90` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H115`-`H117`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL's Row-Level Security (RLS) subsystem from [PostgreSQL Documentation -- Section 5.10: Row Security Policies](https://www.postgresql.org/docs/current/ddl-rowsecurity.html). It documents `USING` vs `WITH CHECK` evaluation across DML commands, `PERMISSIVE` (OR) vs `RESTRICTIVE` (AND) policy composition, table-owner bypass rules (`FORCE ROW LEVEL SECURITY`), and query-planner `LEAKPROOF` barriers.

## 2. Primary Specification & Grounded Mechanics

### 2.1 Default-Deny & Clause Semantics (`USING` vs `WITH CHECK`)

When `ALTER TABLE t ENABLE ROW LEVEL SECURITY` is enabled on a table, PostgreSQL enforces a **default-deny** posture for non-exempt roles: if no policy matches a command, zero rows are visible or modifiable.

- **`USING (expr)`**: Filters **existing** rows visible to `SELECT`, `UPDATE`, and `DELETE`. Rows failing `USING` are silently omitted (they do not raise an error).
- **`WITH CHECK (expr)`**: Validates **new or modified** rows produced by `INSERT` and `UPDATE`. Rows failing `WITH CHECK` abort the statement with an RLS violation error.
- **Implicit `WITH CHECK`**: When a policy specifies `USING` without an explicit `WITH CHECK` (for `ALL` or `UPDATE`), PostgreSQL implicitly uses the `USING` expression as the `WITH CHECK` clause as well, preventing a role from updating a visible row into another tenant's ownership.

### 2.2 `PERMISSIVE` vs `RESTRICTIVE` Combination

Multiple policies applicable to the same role and command combine in two layers:

- **`AS PERMISSIVE` (default)**: Combined with logical **`OR`** -- at least one permissive policy must pass.
- **`AS RESTRICTIVE`**: Combined with logical **`AND`** -- **every** applicable restrictive policy must pass _in addition to_ at least one permissive policy. For example, `CREATE POLICY admin_local_only ON passwd AS RESTRICTIVE TO admin USING (pg_catalog.inet_client_addr() IS NULL)` restricts an `admin` role connecting over a network even when a permissive policy would otherwise allow access.
- **Gotcha**: A table with _only_ `RESTRICTIVE` policies and zero `PERMISSIVE` policies denies all rows, because the permissive OR-group evaluates to `false`.

### 2.3 Table Owners, Superusers & `BYPASSRLS`

- **Superusers** and roles granted `BYPASSRLS` always bypass RLS policies (unless `SET row_security = on` is used to error rather than silently bypass in defensive scripts).
- **Table Owners** bypass RLS by default even without `BYPASSRLS`. To enforce RLS on the table owner as well, execute `ALTER TABLE t FORCE ROW LEVEL SECURITY`.
- **Views (`security_invoker`)**: Prior to `WITH (security_invoker = true)` (PostgreSQL 15+), views executed with the view owner's privileges, potentially bypassing RLS when owned by the table owner or a superuser.

### 2.4 `LEAKPROOF` Functions & Planner Barriers

To stop user-supplied `WHERE` predicates (e.g., division by zero or error-raising functions) from probing hidden rows before RLS filters run, the PostgreSQL planner treats RLS expressions as security barriers:

- Only functions marked **`LEAKPROOF`** (which cannot leak argument values via errors or side effects, such as built-in scalar equality `=`, `<`, `>`) may be pushed ahead of RLS filters or used to drive index scans alongside user predicates.
- Non-`LEAKPROOF` predicates in user queries are evaluated strictly _after_ the RLS `USING` clause, which can shift query plans from index scans to filtered scans if indexes do not align with the RLS tenant key.

## 3. Multi-Tenant Operational Guardrails

| Hazard                                                           | Root Cause                                                         | Guardrail                                                                                                                            |
| ---------------------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------ |
| Application role silently bypasses RLS                           | App connects as table owner or superuser                           | Use a dedicated non-owner `NOBYPASSRLS` application role and enable `FORCE ROW LEVEL SECURITY`                                       |
| `RESTRICTIVE` policy blocks everyone                             | No matching `PERMISSIVE` policy exists for the command             | Always pair `RESTRICTIVE` guardrails with an explicit `PERMISSIVE` baseline policy                                                   |
| Sequential scans on multi-tenant tables                          | Missing composite indexes leading with `(tenant_id, ...)`          | Index `(tenant_id, lookup_key)` and keep RLS `USING` expressions simple (`tenant_id = current_setting('app.tenant_id', true)::uuid`) |
| Connection pool tenant leakage (`PgBouncer` transaction pooling) | Session-level `SET app.tenant_id` leaks across pooled transactions | Always use transaction-scoped `SET LOCAL app.tenant_id = ...` inside an explicit transaction block                                   |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Documentation: 5.10. Row Security Policies -- PostgreSQL](https://www.postgresql.org/docs/current/ddl-rowsecurity.html)
