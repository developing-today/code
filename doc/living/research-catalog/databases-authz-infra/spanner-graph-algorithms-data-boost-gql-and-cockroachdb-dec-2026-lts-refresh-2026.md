# Spanner Graph Algorithms (ISO GQL + Data Boost), QueryData NL-to-GQL & CockroachDB Dec 2026 LTS Refresh

- **Slug**: `spanner-graph-algorithms-data-boost-gql-and-cockroachdb-dec-2026-lts-refresh-2026`
- **Category**: Multi-Shard Distributed & Graph Databases
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Spanner Graph Data Boost Algorithms vs. Self-Hosted Graph for Atlas Starter](./spanner-graph-data-boost-algorithms-vs-self-hosted-for-atlas-starter.md)
  - [Google Cloud Spanner Graph ISO GQL Multi-Shard Property Graph](./google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md)
  - [CockroachDB 26.2 LTS / 26.4 GA & Spanner Omni 2026 Refresh](./cockroachdb-262-lts-264-ga-and-spanner-omni-2026-refresh.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

In **mid-to-late 2026**, **Google Cloud Spanner Graph** closed the gap between transactional multi-shard property graphs and large-scale graph analytics: on **June 2, 2026**, Google launched **Spanner Graph algorithms** (`ModularityClustering`, `PageRank`, and subgraph pipelines) invoked directly inside **ISO GQL** over dedicated **Data Boost** compute with near-zero OLTP impact and direct write-back into Spanner tables ([Google Cloud Blog Jun 2026](https://cloud.google.com/blog/products/databases/introducing-spanner-graph-algorithms)), and on **November 18, 2026**, Spanner added **`QueryData` natural-language-to-GQL** generation ([Spanner Release Notes Dec 2026](https://docs.cloud.google.com/spanner/docs/release-notes)). On the self-hosted distributed SQL side, **CockroachDB** shipped synchronized LTS maintenance updates **`v25.4.24 LTS`** and **`v26.2.15 LTS`** on **December 16, 2026** ([CockroachDB v25.4 Docs](https://docs.cockroachlabs.com/docs/releases/v25.4), [CockroachDB v26.2 Docs](https://docs.cockroachlabs.com/docs/releases/v26.2)).

## 2. Spanner Graph Algorithms Architecture (June–November 2026)

- **Zero-ETL In-Database Graph Analytics**: Previously, running community detection or PageRank over a transactional Spanner Graph required exporting vertices/edges to Spark GraphX, Neo4j GDS, or BigQuery. Spanner Graph now embeds `CALL ModularityClustering(...)` and `CALL PER() PageRank(max_iterations => 20)` directly inside ISO GQL queries ([Google Cloud Blog](https://cloud.google.com/blog/products/databases/introducing-spanner-graph-algorithms)).
- **Workload Isolation via Data Boost**: Algorithm runs execute on auto-provisioned, pay-per-use **Data Boost** compute using a dense topology encoding optimized for random access—preventing billion-edge iterative graph traversals from starving live production OLTP latency.
- **Closed-Loop Write-Back**: `EXPORT DATA OPTIONS(format='CLOUD_SPANNER', table='Account', write_mode='update_ignore_all')` (or GCS export) writes computed `community_id` or `pagerank_score` properties straight back onto Spanner nodes, letting a subsequent transactional GQL `MATCH` immediately traverse the highest-scoring subgraph.
- **NL-to-GQL (`QueryData`, Nov 18, 2026)**: Generates ISO GQL queries from natural-language questions over Spanner Graph schemas ([Spanner Release Notes](https://docs.cloud.google.com/spanner/docs/release-notes)).

## 3. Trade-Offs & Distributed SQL Positioning (Spanner vs. CockroachDB LTS)

- **Vendor-Managed Scale vs. Self-Hosted Sovereignty**: Spanner Graph's Data Boost algorithms are compelling for GCP-hosted workloads (especially when GCP credits are available) that need multi-shard ACID + graph analytics without operating a second graph cluster. However, they are GCP-locked and require Spanner's Enterprise/Data Boost billing model.
- **CockroachDB Dual-LTS Stability**: For self-hosted / Talos / multi-cloud distributed SQL without cloud lock-in, CockroachDB's active **`v25.4.24 LTS`** and **`v26.2.15 LTS`** lines (updated Dec 16, 2026) provide predictable Raft-replicated SQL stability, though they lack native ISO GQL + isolated Data Boost graph algorithm engines.

## 4. Cross-Platform, Wasm & Android Implications

- **Client Access via Standard APIs**: Both Spanner (gRPC/REST) and CockroachDB (Postgres wire protocol) sit behind edge/API layers (`id`, Cloudflare Workers), keeping Android and Wasm clients decoupled from database internals.

## 5. Concrete Relevance to `developing-today/code` (`atlas`, `super` & GCP Credits)

- **Prototyping `atlas` Graph Analytics on GCP**: Spanner Graph's closed-loop `ModularityClustering` -> `PageRank` -> GQL `MATCH` workflow on Data Boost is an ideal zero-ETL benchmark target for `atlas` knowledge/dependency graphs using GCP credits, while keeping a portable Postgres/self-hosted graph abstraction for non-GCP deployments.
- **Pinning CockroachDB LTS**: Any `super` / `fleet` self-hosted CockroachDB tests should pin `v26.2.15 LTS` (or `v25.4.24 LTS`) rather than unpinned innovation builds.

## 6. Verification & Epistemic Notes

- **Verified Facts**: June 2, 2026 Spanner Graph algorithms (`ModularityClustering`, `PageRank`, Data Boost isolation, `EXPORT DATA` write-back), November 18, 2026 `QueryData` NL-to-GQL release note, and December 16, 2026 CockroachDB `v25.4.24 LTS` / `v26.2.15 LTS` releases are verified directly from Google Cloud and CockroachDB official documentation.
- **Vendor Claims**: "Tens of billions of edges within minutes" and "near-zero transactional impact" are Google Cloud blog statements; exact latency/cost must be benchmarked per schema.
