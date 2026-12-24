# Starter Draft: `Memgraph 3.15` & `MemGQL` vs. `Neo4j` & `Spanner Graph` for `Atlas`

- **Status**: `r1` (Starter Draft — Queued for Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [memgraph-38-to-315-2025-2026-cpp-graph-db-supernode-writes-memgql-federation-vector-single-store-and-mcp-server-2026.md](./memgraph-38-to-315-2025-2026-cpp-graph-db-supernode-writes-memgql-federation-vector-single-store-and-mcp-server-2026.md)
  - [spanner-graph-gql-vs-self-hosted-graph-for-atlas-and-fleet.md](./spanner-graph-gql-vs-self-hosted-graph-for-atlas-and-fleet.md)

## Goal

Benchmark **Memgraph `3.15`** (C++ in-memory + concurrent supernode writes + `MemGQL` federation + Docker Hub MCP Server) against Neo4j (`2026` CalVer) and Spanner Graph for `Atlas` knowledge-graph and GraphRAG workloads.

## Open Questions for `r2`

1. What is the real-world RAM footprint of `Memgraph 3.15` vector + graph indexes vs. Neo4j JVM heap on a 10M-edge `Atlas` dataset?
2. Which HA and multi-tenancy features require a paid Memgraph Enterprise license?
3. Can `MemGQL` federate directly against our CloudNativePG `1.30` tables with acceptable latency?
