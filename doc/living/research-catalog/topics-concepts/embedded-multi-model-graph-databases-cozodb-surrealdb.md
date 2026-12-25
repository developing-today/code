# Embedded & Multi-Model Graph Databases: CozoDB (Datalog) vs. SurrealDB

- **Status**: Deep Research
- **Lane**: Research Library Lane 4 — Databases, AuthZ & Infra (`b010`)
- **Last Verified**: 2026-12-21
- **Related Issues**: `#20785`
- **Related Catalog Entries**:
  - [Graph Sharding (`1M -> 10M -> 100M -> 1B+`)](graph-sharding-100m-to-1b.md)
  - [FalkorDB: GraphBLAS Sparse-Matrix Graph Engine](../software-tools/falkordb-graphblas-sparse-matrix-graph-engine.md)
  - [Lane 4 Batch 010 Status](../STATUS-lane4-b010.md)

## Overview

Modern Rust-based local-first apps, knowledge graphs, and AI-agent memory layers often want graph traversals, relational integrity, vector recall, and temporal history without operating a sprawling polyglot stack (Postgres + Neo4j + Pinecone + Redis). **CozoDB** and **SurrealDB** represent two prominent Rust-native designs in this space—diverging sharply in query paradigm, deployment topology, licensing, and active maintenance health.

## Architecture & Maintenance Comparison

| Dimension                              | CozoDB                                                                                                                                                                            | SurrealDB                                                                                                                                                       |
| -------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Core Model & Query Language**        | Relational + Graph + Vector queried via **embedded Datalog** (recursive rules, built-in graph algorithms like PageRank, HNSW vector search, MinHash-LSH dedup, FTS, time travel). | Multi-model (Document, Graph via record links/edges, Relational, Vector, KV/Time-series) queried via **SurrealQL** with live queries and row-level permissions. |
| **Deployment Modes**                   | Strictly embeddable / single-node across languages (Rust, Python, JS/WASM, mobile) with snapshot isolation.                                                                       | Embedded library, single-node server, serverless edge (Cloudflare), or distributed compute decoupled from storage (e.g., **TiKV**).                             |
| **License**                            | **MPL-2.0** (FOSS).                                                                                                                                                               | **BUSL-1.1** (source-available).                                                                                                                                |
| **Maintenance Health (Verified 2026)** | **Inactive**: Main repository has had no commits since December 2024; latest release remains `v0.7.6` (December 2023).                                                            | **Active**: Ongoing releases (SurrealDB 4 era, active cloud/edge/agent-memory roadmap).                                                                         |

## Design Trade-Offs & Failure Modes

- **CozoDB's Datalog Expressiveness vs. Abandonment Risk**: Datalog excels at recursive transitive closures, ReBAC-style reachability queries, and time-travel snapshots in an embedded Rust binary (vendor-reported ~100K OLTP QPS and 32M-edge PageRank in ~30s on a laptop). However, adopting an unmaintained engine (`v0.7.6`, no commits since Dec 2024) introduces severe dependency-rot and bug-fix risk for long-lived production systems.
- **SurrealDB's Consolidation vs. Specialization**: Decoupling SurrealQL compute from TiKV storage allows scaling from embedded local prototypes to distributed clusters, and vendor benchmarks (Feb 2026) claim competitive mixed-workload throughput. However, multi-model abstraction layers carry higher query-planner complexity and BUSL-1.1 licensing constraints compared to Apache-2.0/MPL-2.0 embedded stores or purpose-built SQLite/FalkorDB engines.

## Concrete Relevance to `developing-today/code`

- Validates keeping `id-graph/v1` and `id-store` grounded on well-maintained, permissive storage foundations (SQLite/libSQL + explicit Rust index/sharding logic) rather than taking a hard dependency on inactive embedded graph engines like CozoDB, while borrowing Datalog-style recursive query semantics and SurrealDB-style record-link modeling where appropriate.

## Verified References

- [CozoDB Official Overview & Features](https://www.cozodb.org/)
- [CozoDB vs. SurrealDB Comparison & Repository Activity Audit — GDB-Engines](https://gdb-engines.com/compare/cozodb-vs-surrealdb/)
- [Where SurrealDB Fits in Your Stack (March 2026) — SurrealDB](https://surrealdb.com/blog/where-surrealdb-fits-in-your-stack)
