# Policy Pushdown & Query Planning for SQL and Graph Databases (Cerbos, OPA, Cedar, ReBAC)

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [Cerbos (v0.49–v0.58.0): ePDP v2, Strict Evaluation & Query Planning](./cerbos-epdp-wasm-pbac-query-plan-2026.md)

## Scope & Research Questions

1. Compare partial-evaluation query pushdown across **Cerbos** (`PlanResources` + CEL AST adapters), **OPA** (Rego Compile API), **Cedar** (symbolic/partial evaluation), and **ReBAC** (`LookupResources` in SpiceDB/OpenFGA).
2. Analyze soundness pitfalls in query planning (e.g., `DENY`-only policy overrides, nullable SQL columns, three-valued logic, and pagination count leaks) and how Cerbos `v0.58.0`'s differential `Plan`-vs-`Check` residual testing mitigates them.
3. Design a clean PostgreSQL (`sqlx`/Drizzle) and ISO GQL/Cypher pushdown pattern for `Super` and `id` list endpoints.

## Initial Takeaways & Gaps

- **Takeaway**: Pushing authorization predicates into SQL `WHERE` clauses eliminates N+1 PDP calls and preserves index scans/keyset pagination, but requires strict differential tests to ensure query plans never drift from point `Check` semantics.
- **Gap**: Needs `r2` benchmark comparing `PlanResources` + SQL `WHERE` vs. ReBAC `LookupResources` ID-list joins at `10K`–`1M` rows.
