# FalkorDB: GraphBLAS Sparse-Matrix Property Graph Engine

- **Status**: Starter Draft
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`b010`)
- **Last Verified**: 2026-12-21
- **Related Issues**: `#20785`
- **Related Catalog Entries**:
  - [Graph Sharding (`1M -> 10M -> 100M -> 1B+`)](../topics-concepts/graph-sharding-100m-to-1b.md)
  - [Embedded & Multi-Model Graph Databases: CozoDB vs. SurrealDB](../topics-concepts/embedded-multi-model-graph-databases-cozodb-surrealdb.md)
  - [Lane 4 Batch 010 Status](../STATUS-lane4-b010.md)

## Summary

**FalkorDB** (dual-licensed **SSPLv1 / AGPLv3**, built as a Valkey/Redis module with a Rust implementation) represents property graphs as **sparse adjacency matrices** (Compressed Sparse Columns / CSC) and executes multi-hop **openCypher** traversals as parallel linear-algebra matrix multiplications via **GraphBLAS** (e.g., two-hop friends-of-friends as $F^2$).

## Key Design Trade-Offs

- **Strengths**: In-memory sparse matrices handle high-degree "super-node" traversals far more gracefully than pointer-chasing adjacency lists, support thousands of isolated multi-tenant graphs in one deployment, and pair graph traversals with native vector/FTS indexes for GraphRAG.
- **Limitations**: RAM-resident execution (with snapshot/AOF persistence) constrains total graph size relative to disk-backed stores like SQLite/Pebble, and SSPLv1/AGPLv3 licensing requires care for commercial hosted embedding.

## Open Research Questions

- Benchmarking FalkorDB sparse-matrix multi-hop latency vs. `id-store` SQLite edge indexes on 10M-edge social/knowledge graphs with high-degree super nodes.

## Verified References

- [FalkorDB Architecture & Design Principles](https://docs.falkordb.com/design)
- [FalkorDB GitHub Repository (Rust + GraphBLAS)](https://github.com/falkordb/falkordb)
- [Graph Database Anti-Patterns: Super Nodes & Sparse Matrix Execution (May 2026)](https://www.falkordb.com/blog/graph-database-anti-patterns-ai-performance/)
