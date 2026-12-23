---
slug: google-cloud-spanner-graph-iso-gql-2025-to-nov-2026-path-patterns-graphrag-and-querydata-nl-to-gql-2026
title: "Google Cloud Spanner Graph (ISO GQL, Jan 2025 – Nov 2026): Unified Multi-Shard Relational + Property Graph + Vector Search, IS_ACYCLIC Paths, Spanner Graph Notebook & QueryData NL-to-GQL"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - spanner-graph-iso-gql-and-gcp-credits-evaluation-for-id-and-super.md
  - cockroachdb-v252-to-v254-lts-and-v261-2025-2026-c-spann-rabitq-vector-indexing-rls-and-buffered-writes-2026.md
---

# `Google Cloud Spanner Graph` (`ISO GQL`, Jan 2025 – Nov 2026): Unified Multi-Shard Relational + Property Graph + Vector Search, `IS_ACYCLIC` Paths, `Spanner Graph Notebook` & `QueryData` NL-to-GQL

## Summary

Generally available since **January 31, 2025** and continuously expanded through **November 2026** (including **`QueryData`** natural-language-to-GQL generation on **November 18, 2026**), **`Google Cloud Spanner Graph`** layers an **ISO GQL**-compatible property-graph engine directly over Spanner's TrueTime multi-shard relational tables—unifying ACID relational queries, multi-hop graph traversals (`IS_ACYCLIC(p)`, bounded path patterns `->{2,5}`), full-text search, and vector search (`GraphRAG`) without maintaining a separate Neo4j/graph ETL pipeline.

## Architecture & Evolution

- **Zero-ETL Property Graph Over Relational Tables**:
  - Developers project existing Spanner relational tables as graph nodes and edges (`CREATE PROPERTY GRAPH`) and query them with standard **ISO GQL** (e.g., `GRAPH FinGraph MATCH p = (:Account)-[:Transfers]->{2,5}(:Account) RETURN IS_ACYCLIC(p), TO_JSON(p)`), inheriting Spanner's external consistency, horizontal sharding, and zero-downtime scaling.
- **2025–2026 Developer & AI Ecosystem**:
  - **Open-Source `Spanner Graph Notebook`**: Ships natively in Google Colab and Jupyter with GQL magic commands and interactive node/edge layout inspection.
  - **`GraphRAG` + `Vertex AI` + `LangChain`**: Combines vector similarity retrieval with explicit multi-hop graph context in one transactional store.
  - **`QueryData` NL-to-GQL (Nov 18, 2026)**: Generates ISO GQL queries directly from natural-language questions over defined Spanner Graph schemas.

## Design Trade-Offs & Failure Modes

- **Cloud-Managed Lock-In & Minimum Cost Floor**: Spanner is a proprietary Google Cloud managed service (no self-hosted open-source engine for bare-metal `Talos` homelabs); ideal when leveraging **GCP credits** or needing global multi-region TrueTime consistency, but pair with a portable schema/ReBAC abstraction if self-hosted portability is required.

## Cross-Platform, Wasm & Android Implications

- Accessed via gRPC/REST/PostgreSQL-dialect clients from Rust, Go, Python, and JS backends; local development uses the Spanner Emulator in Docker/Nix.

## Concrete Relevance to `developing-today/code`

- **GCP Credits Graph + AuthZ Prototype**: Evaluate **[`Spanner Graph` (`ISO GQL`) using GCP credits for unified knowledge-graph & ReBAC experiments](spanner-graph-iso-gql-and-gcp-credits-evaluation-for-id-and-super.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Spanner Graph` GA (Jan 31, 2025), ISO GQL compatibility, `path` data type & `IS_ACYCLIC(p)` / `TO_JSON(p)`, open-source `Spanner Graph Notebook` (Colab/Jupyter), `LangChain` `GraphRAG` & `Vertex AI` integration, and `QueryData` NL-to-GQL release (Nov 18, 2026) are verified directly from `cloud.google.com` and `docs.cloud.google.com/spanner/docs/release-notes`.

## Primary Citations

- [Google Cloud Blog — `Spanner Graph` Is Now GA (`ISO GQL`, `IS_ACYCLIC`, `GraphRAG`, Notebook, Jan 31, 2025)](https://cloud.google.com/blog/products/databases/spanner-graph-is-now-ga)
- [Google Cloud Docs — `Spanner` Release Notes (`QueryData` NL-to-GQL, Nov 18, 2026)](https://docs.cloud.google.com/spanner/docs/release-notes)
- [InfoQ — Graph Database News (`Spanner Graph` ISO GQL & `SQL/PGQ`, 2024–2026)](https://www.infoq.com/GraphDatabase/news/)
