# Spanner Graph Data Boost Algorithms vs. Self-Hosted Graph for Atlas (Starter Draft)

- **Slug**: `spanner-graph-data-boost-algorithms-vs-self-hosted-for-atlas-starter`
- **Category**: Graph Analytics & Multi-Cloud Architecture
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Spanner Graph Algorithms (ISO GQL + Data Boost), QueryData NL-to-GQL & CockroachDB Dec 2026 LTS Refresh](./spanner-graph-algorithms-data-boost-gql-and-cockroachdb-dec-2026-lts-refresh-2026.md)
- **Tracking**: `Refs #20785`

## Seed Scope

Compare Spanner Graph's zero-ETL Data Boost `ModularityClustering`/`PageRank` + `QueryData` NL-to-GQL against self-hosted graph engines (`Memgraph`, `Oxigraph`, Postgres recursive CTEs) for `atlas` on GCP credits vs. homelab.
