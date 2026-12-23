---
slug: neo4j-infinigraph-and-pbac-vs-spanner-graph-for-atlas
title: "Comparing Neo4j Infinigraph & Native PBAC vs. Spanner Graph & Embedded Rust Graphs for Atlas"
category: databases-authz-infra
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - neo4j-2025-2026-calver-cypher-25-infinigraph-property-sharding-gql-pbac-and-cypher-debugger-2026.md
---

# Comparing `Neo4j Infinigraph` & Native `PBAC` vs. `Spanner Graph` & Embedded Rust Graphs for `Atlas`

## Starter Summary

Applies [`Neo4j 2025–2026` (`Cypher 25`, `ISO GQL`, `Infinigraph` property sharding, native `PBAC`/`ABAC`, hybrid `MATCH ... SEARCH`)](neo4j-2025-2026-calver-cypher-25-infinigraph-property-sharding-gql-pbac-and-cypher-debugger-2026.md) to `Atlas` and `Super` graph-store selection.

## Key Questions for `r2` Promotion

1. **Licensing & Ops Boundary**: Contrast `Neo4j` Enterprise gating (`Infinigraph`, `PBAC`) against `Spanner Graph` (GCP credits) and Apache/MIT embedded Rust graphs.
2. **GQL Portability**: Verify which `ISO GQL` subset (`IS LABELED`, path patterns) is portable between `Neo4j` and `Spanner Graph`.

## Primary Citations

- [Neo4j Operations Manual — Changes in `Neo4j 2025–2026` Series](https://neo4j.com/docs/operations-manual/current/changes-2025-2026/)
