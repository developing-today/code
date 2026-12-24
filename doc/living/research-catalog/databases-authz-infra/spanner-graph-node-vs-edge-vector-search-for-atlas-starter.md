# Spanner Graph Node-vs-Edge Vector Search Benchmark for `atlas` (Starter Draft)

- **Slug**: `spanner-graph-node-vs-edge-vector-search-for-atlas-starter`
- **Category**: GraphRAG Schema Modeling & Vector Indexing
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Google Cloud Spanner Graph (Late 2026 Refresh)](./spanner-graph-vector-knn-ann-and-querydata-gql-2026-refresh.md)
  - [Google Cloud Spanner Graph ISO GQL (2025–2026)](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Reifying embedding-bearing relationships as intermediate node tables in `atlas` unlocks Spanner Graph ANN vector indexes (`APPROX_DOT_PRODUCT`) without sacrificing ISO GQL traversal ergonomics or portability to self-hosted graph backends.

## Open Questions & Prototype Plan

1. Compare query latency and storage overhead of reified edge-nodes (ANN indexed) vs. native edge exact-KNN on a 1M-edge synthetic `atlas` graph.
2. Evaluate `QueryData` natural-language-to-GQL accuracy on reified vs. direct-edge schemas.
