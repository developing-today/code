---
slug: google-cloud-spanner-graph-iso-gql-2025-2026-unified-sql-graph-vector-and-enterprise-edition-constraints-2026
title: "Google Cloud Spanner Graph (ISO GQL, GA Jan 2025 – Dec 2026): Unified Multi-Shard SQL + Property Graph + Vector/Full-Text Search & Enterprise-Edition Constraints"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - spanner-graph-vs-postgres-pgvector-for-gcp-credit-workloads.md
---

# `Google Cloud Spanner Graph` (`ISO GQL`, GA Jan 2025 – Dec 2026): Unified Multi-Shard SQL + Property Graph + Vector/Full-Text Search & Enterprise-Edition Constraints

## Summary

Generally available since **January 31, 2025** and continuously expanded through **December 2026**, **`Spanner Graph`** layers **ISO Graph Query Language (`GQL`)** declaratively over standard Google Cloud Spanner tables—unifying **relational SQL, property-graph traversals (`IS_ACYCLIC`, path variables), vector similarity search, and full-text search** inside a single transparently sharded, `99.999%`-availability, strongly consistent database. Crucially, however, **`Spanner Graph` does NOT support the PostgreSQL interface** (GoogleSQL dialect only) and **requires Spanner Enterprise or Enterprise Plus edition**, making it a targeted fit for high-value GCP-credit workloads rather than a drop-in Postgres replacement.

## Architecture & Evolution

- **Zero-ETL Declarative Graph Projection Over Relational Tables**:
  - Instead of syncing operational tables into a separate graph engine (`Neo4j`), teams declare a property graph schema mapping existing Spanner node/edge tables directly to `ISO GQL` patterns—eliminating dangling edges via Spanner's global ACID transactions and automatic horizontal sharding.
  - Supports late-binding SQL + GQL interoperability in a single query (`GRAPH FinGraph MATCH p = (:Account)-[:Transfers]->{2,5}(:Account) RETURN IS_ACYCLIC(p), TO_JSON(p)`), paired with built-in **vector search + full-text search** for **GraphRAG** (`LangChain` + open-source `Spanner Graph Notebook` in Colab/Jupyter).
- **Enterprise Governance**:
  - Inherits Spanner CMEK, VPC-SC, Access Transparency, fine-grained table/column IAM, and Vertex AI / Gemini Agent Platform model integration.

## Design Trade-Offs & Failure Modes

- **No PostgreSQL Dialect Support (`docs.cloud.google.com`, Dec 17, 2026)**: Applications using `Spanner Graph` must speak **GoogleSQL**—preventing direct wire-protocol portability with self-hosted `PostgreSQL` / `CloudNativePG` unless queries are abstracted behind a repository layer!
- **Edition Cost Floor**: Requiring **Spanner Enterprise or Enterprise Plus** edition carries a higher baseline hourly cost than Standard edition or single-node homelab PostgreSQL—monitor GCP credit burn closely before provisioning persistent instances.

## Cross-Platform, Wasm & Android Implications

- Managed GCP cloud database accessed via gRPC/REST/client SDKs from Rust, Go, Python, or edge workers (`Launchpad`/`Super`), never embedded on-device.

## Concrete Relevance to `developing-today/code`

- **GCP Credit Architecture**: Compare **[`Spanner Graph` vs. self-hosted `PostgreSQL` + `pgvector` / `Apache AGE` for GCP-credit workloads](spanner-graph-vs-postgres-pgvector-for-gcp-credit-workloads.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Spanner Graph` GA (Jan 31, 2025), ISO `GQL` + SQL interoperability, `IS_ACYCLIC` path functions, integrated vector + full-text search, `Spanner Graph Notebook` / `LangChain` GraphRAG, and the explicit constraints (**no PostgreSQL interface support**; **Enterprise or Enterprise Plus edition required**) are verified directly from `cloud.google.com/products/spanner/graph`, `cloud.google.com/blog/products/databases/spanner-graph-is-now-ga`, and `docs.cloud.google.com/spanner/docs/graph/overview` (Dec 17, 2026).

## Primary Citations

- [Google Cloud Docs — `Spanner Graph` Overview (No PG Interface & Enterprise Edition Requirement, Dec 17, 2026)](https://docs.cloud.google.com/spanner/docs/graph/overview)
- [Google Cloud Blog — `Spanner Graph` Is Now GA (`ISO GQL`, `GraphRAG`, `Spanner Graph Notebook`, Jan 31, 2025)](https://cloud.google.com/blog/products/databases/spanner-graph-is-now-ga)
- [Google Cloud — `Spanner Graph` Product Architecture (Unified SQL + GQL + Vector + Full-Text)](https://cloud.google.com/products/spanner/graph)
