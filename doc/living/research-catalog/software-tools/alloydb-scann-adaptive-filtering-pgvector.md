# AlloyDB AI ScaNN Vector Indexing & Adaptive Filtering vs. Standard `pgvector`

- **Slug**: `alloydb-scann-adaptive-filtering-pgvector`
- **Category**: `software-tools`
- **Lane**: `lane-4 (databases-authz-infra)`
- **Status**: `r1` (Starter Draft — Queued for Deep Research)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Related Items**:
  - [Multi-Model Operational Databases for GraphRAG](../topics-concepts/spanner-graph-alloydb-multimodel-graphrag.md)
  - [Turso & libSQL](./turso-libsql.md)
  - [Latency Ladder](../crosscutting/latency-ladder.md)

## Overview

Standard PostgreSQL `pgvector` HNSW/IVFFlat indexes frequently degrade in recall or latency when combined with selective relational `WHERE` predicates (such as tenant isolation, ACL filters, or recency windows), because post-filtering discards candidates after ANN search. **Google Cloud AlloyDB AI** pairs Google Research's **ScaNN** (Scalable Nearest Neighbors) vector index with **adaptive filtering** inside PostgreSQL to dynamically choose optimal index traversal vs. relational filtering plans.

## Initial Verified Findings (Late 2026)

- **Multi-Model Consolidation**: AlloyDB stores operational tables, `pgvector`/ScaNN embeddings, and in-database embedding generation in a single PostgreSQL-compatible cluster, avoiding external vector database ETL.
- **Adaptive Filtering**: The planner estimates predicate selectivity to avoid HNSW graph-disconnect recall collapse on filtered multi-tenant queries.

## Open Questions for Deep Research (`r2`)

1. Compare AlloyDB ScaNN recall/QPS and memory footprint against open-source `pgvector` iterative scans (v0.8+), `pgvectorscale` (DiskANN), and Turso/libSQL `DiskANN` (`F32_BLOB`).
2. Evaluate cost and vendor lock-in trade-offs for `Super`/`Fleet` self-hosted Postgres vs. managed AlloyDB.

## Primary Links

- [Google Cloud Developer Forums — Architect's Guide to GraphRAG (AlloyDB AI & ScaNN, Sep 2026)](https://discuss.google.dev/t/architect-s-guide-to-graphrag-from-decoupled-stacks-to-multi-model-engines/398228)
