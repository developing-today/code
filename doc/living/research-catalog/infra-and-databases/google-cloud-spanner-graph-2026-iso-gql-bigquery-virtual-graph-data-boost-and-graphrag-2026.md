---
slug: google-cloud-spanner-graph-2026-iso-gql-bigquery-virtual-graph-data-boost-and-graphrag-2026
title: "Google Cloud Spanner Graph (2025–Dec 2026): Unified ISO GQL, BigQuery Graph Virtual Graphs (Data Boost), Reverse ETL & QueryData Natural-Language GQL"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - spanner-graph-data-boost-and-graphrag-on-gcp-credits-for-super.md
---

# `Google Cloud Spanner Graph` (2025–Dec 2026): Unified `ISO GQL`, `BigQuery Graph` Virtual Graphs (`Data Boost`), Reverse ETL & `QueryData` Natural-Language GQL

## Summary

Since reaching **General Availability on January 31, 2025**, **`Google Cloud Spanner Graph`** has evolved through **April–December 2026** into a unified operational + analytical graph platform: exposing native **`ISO GQL`** directly over Spanner relational tables (combining graph traversal with vector search, full-text search, and TrueTime consistency), federating live operational Spanner nodes with historical **`BigQuery Graph`** edges via zero-ETL **`CREATE EXTERNAL SCHEMA` + `Data Boost`** virtual graphs, pushing analytical features back via `EXPORT DATA` reverse ETL, and adding **`QueryData`** natural-language-to-GQL generation (Dec 17, 2026).

## Architecture & Evolution

- **Zero-Copy Property Graphs Over Relational Tables**:
  - `CREATE PROPERTY GRAPH` projects existing Spanner relational tables as `NODE TABLES` and `EDGE TABLES` with no separate graph engine to sync—preserving Spanner's horizontal sharding, ACID transactions, and global consistency.
  - Supports path variables, bounded hops (`-[:Transfers]->{2,5}`), `PATH_LENGTH(p)`, `IS_ACYCLIC(p)`, and `TO_JSON(p)`, plus native **GraphRAG** combining vector search + full-text search + graph traversals.
- **Unified `Spanner Graph` + `BigQuery Graph` (Apr 14, 2026)**:
  - **Virtual Graphs via `Data Boost`**: `CREATE EXTERNAL SCHEMA` connects BigQuery directly to Spanner using isolated `Data Boost` compute—letting one `GRAPH bigquery.FinGraph MATCH ...` query traverse live Spanner tables and historical BigQuery logs simultaneously with zero impact on OLTP latency!
  - **Reverse ETL**: `EXPORT DATA OPTIONS (format='CLOUD_SPANNER', ...)` writes analytical BigQuery tables straight back into Spanner Graph without external ETL pipelines.
- **Developer Tooling (2025–Dec 2026)**:
  - Open-source **`Spanner Graph Notebook`** (Colab/Jupyter GQL magics & visualization), Spanner Studio Graph Explorer, and **`QueryData`** (natural-language to GQL, Dec 17, 2026).

## Design Trade-Offs & Failure Modes

- **GCP Lock-In & Cost Floor**: Unlike self-hosted PostgreSQL/DuckDB or CockroachDB, `Spanner Graph` + `BigQuery Data Boost` is strictly GCP-managed—best leveraged selectively for workloads funded by GCP credits or requiring true global multi-region ACID + graph + vector.
- **Schema Design Discipline**: Poorly interleaved edge/node keys can cause cross-split fan-out during deep multi-hop traversals; keeping hop bounds explicit (`{2,5}`) and co-locating hot subgraphs is essential.

## Cross-Platform, Wasm & Android Implications

- Accessed over standard gRPC/REST/PostgreSQL-interface clients from Rust, Go, TypeScript, and Python (`Super`/`Fleet` backend services), with zero client-side graph runtime footprint.

## Concrete Relevance to `developing-today/code`

- **GCP-Credit GraphRAG & Analytics**: Evaluate **[`Spanner Graph` + `Data Boost` virtual graphs for `Super` GraphRAG on GCP credits](spanner-graph-data-boost-and-graphrag-on-gcp-credits-for-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Spanner Graph` GA (Jan 31, 2025: `ISO GQL`, `IS_ACYCLIC`, vector + full-text GraphRAG, `Spanner Graph Notebook`), unified `Spanner Graph` + `BigQuery Graph` (`CREATE EXTERNAL SCHEMA` + `Data Boost` virtual graphs + `EXPORT DATA` reverse ETL, Apr 14, 2026), and `QueryData` NL-to-GQL (Dec 17, 2026) are verified from `cloud.google.com/blog/` and `docs.cloud.google.com/spanner/docs/release-notes`.

## Primary Citations

- [Google Cloud Blog — Unified `Spanner Graph` & `BigQuery Graph` (`Data Boost` Virtual Graphs & Reverse ETL, Apr 14, 2026)](https://cloud.google.com/blog/products/data-analytics/the-unified-graph-solution-with-spanner-graph-and-bigquery-graph)
- [Google Cloud Blog — `Spanner Graph` Is Now GA (`ISO GQL`, GraphRAG & `Spanner Graph Notebook`, Jan 31, 2025)](https://cloud.google.com/blog/products/databases/spanner-graph-is-now-ga)
- [Google Cloud Docs — Spanner Release Notes (`QueryData` GQL & Vector Support, Dec 17, 2026)](https://docs.cloud.google.com/spanner/docs/release-notes)
