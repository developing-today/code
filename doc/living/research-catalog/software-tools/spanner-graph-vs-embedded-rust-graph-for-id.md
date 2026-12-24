---
slug: spanner-graph-vs-embedded-rust-graph-for-id
title: "Comparing Spanner Graph (ISO GQL) with Embedded Rust Graph Indexes for id Knowledge Graphs"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - spanner-graph-iso-gql-data-boost-spanner-omni-2026.md
---

# Comparing `Spanner Graph` (ISO GQL) with Embedded Rust Graph Indexes for `id` Knowledge Graphs

## Starter Summary

Contrasts [Google Cloud `Spanner Graph` (ISO GQL + `Data Boost`)](spanner-graph-iso-gql-data-boost-spanner-omni-2026.md) against embedded Rust graph engines (`Kuzu`, `CozoDB`, or SQLite-backed adjacency tables) for local-first `id` knowledge graphs.

## Key Questions for `r2` Promotion

1. **ISO GQL Subset Portability**: Identify a clean ISO GQL subset usable across both local embedded engines and cloud Spanner Graph.
2. **GraphRAG Latency**: Compare local NVMe traversal vs. Spanner Graph round-trips for multi-hop entity retrieval.

## Primary Citations

- [Google Cloud Blog — Multi-Model Spanner & ISO GQL (Jun 30, 2026)](https://cloud.google.com/blog/products/databases/the-power-of-multi-model-spanner-for-the-agentic-era)
