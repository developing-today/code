# SurrealDB v3.3.4 Tenant Isolation & Inline Graph Evaluation for Atlas (Starter Draft)

- **Slug**: `surrealdb-334-tenant-isolation-and-inline-graph-eval-for-atlas-starter`
- **Category**: Multi-Model Graph Databases & Security
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [SurrealDB 3.1–3.3 (v3.3.0–v3.3.4, Late 2026): Adjacency-Inlined Graphs, Default ISO GQL, Stateless MCP & Multi-Tenant Advisories](./surrealdb-33-inline-graph-adjacency-iso-gql-stateless-mcp-and-security-advisories-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Benchmark SurrealDB `>= v3.3.4` for `atlas` with explicit security guardrails:

1. **Security Floor**: Enforce `>= v3.3.4` (patching `GHSA-vx2p-7hhm-wv62`, `GHSA-2v9j-645m-pcrq`, `GHSA-w5v9-jc5f-5rmc`, `GHSA-3vw5-j55x-486h`, and `3.3.1` capability bypass), plus `--query-timeout` and `api::req::max_body`.
2. **Graph Locality Benchmark**: Measure `LIGHTWEIGHT` + `INLINE` edge fields vs. LadybugDB and HelixDB on bounded-degree `atlas` graphs.
