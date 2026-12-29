---
slug: google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026
title: "Google Cloud Spanner Graph (2025–2026): ISO GQL + SQL Interop, Transparent Multi-Shard Property Graphs, Built-In Vector/Full-Text Search & Enterprise-Edition / Non-PostgreSQL Constraints"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - spanner-graph-gql-vs-self-hosted-graph-for-atlas-and-fleet.md
  - cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md
---

# `Google Cloud Spanner Graph` (2025–2026): ISO `GQL` + SQL Interop, Transparent Multi-Shard Property Graphs, Built-In Vector/Full-Text Search & Enterprise-Edition / Non-PostgreSQL Constraints

## Summary

**`Google Cloud Spanner Graph`** brings **ISO Graph Query Language (`GQL`)** property graphs natively onto Spanner's transparently sharded, strongly consistent (`99.999%` SLA) relational engine—enabling unified **GQL + SQL + full-text + vector search** (`GraphRAG`, fraud detection, social/permission graphs) with zero ETL and zero dangling edges. However, two critical architectural boundaries apply: **`Spanner Graph` does NOT support Spanner's PostgreSQL interface** (GoogleSQL dialect only) and requires **Spanner Enterprise or Enterprise Plus edition**.

## Architecture & Key Capabilities

- **Declarative Relational-to-Graph Mapping**:
  - Store entities and relationships in standard Spanner tables, then project them into a property graph via a declarative graph schema—allowing late-bound model choice per query (SQL for OLTP writes/joins, ISO `GQL` for multi-hop pattern matching).
- **Strong Consistency & Elastic Multi-Shard Scale**:
  - Inherits Spanner's automatic horizontal sharding and TrueTime external consistency, preventing dangling edges or stale cross-shard graph traversals under concurrent updates.
- **Hybrid Search + Security**:
  - Combines semantic vector search or keyword full-text search with multi-hop `GQL` traversal in a single query; inherits CMEK, VPC-SC, Access Transparency, IAM, and table/column-level fine-grained access control.

## Design Trade-Offs & Failure Modes

- **GoogleSQL-Only (No PostgreSQL Interface)**: Explicitly documented as unsupported on Spanner's PostgreSQL interface—teams standardizing on `pgwire`/PostgreSQL drivers cannot use `Spanner Graph` without adopting GoogleSQL clients.
- **Enterprise Edition Cost Floor**: Unavailable on Spanner Standard edition; requires Enterprise or Enterprise Plus pricing, making it overkill for small homelab workloads unless backed by GCP credits or high-scale multi-region SLAs.

## Concrete Relevance to `developing-today/code`

- **`Atlas` & `Fleet` Relationship Graphs**: Compare **[`Spanner Graph` (`GQL` on GCP credits) vs. self-hosted graph / `SpiceDB` ReBAC for `Atlas` and `Fleet`](spanner-graph-gql-vs-self-hosted-graph-for-atlas-and-fleet.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: ISO `GQL` + SQL interoperability, declarative table-to-graph schema, integrated full-text + vector search, lack of PostgreSQL-interface support, and Enterprise / Enterprise Plus edition requirement are verified directly from `docs.cloud.google.com/spanner/docs/graph/overview` (Dec 17, 2026) and `cloud.google.com/products/spanner/graph`.
- **Vendor Claims**: `99.999%` availability SLA and Credit Karma `130M+` member fraud-detection case study are Google Cloud marketing statements.

## Primary Citations

- [Google Cloud Docs — `Spanner Graph` Overview (Updated Dec 17, 2026: No PostgreSQL Interface, Enterprise Editions)](https://docs.cloud.google.com/spanner/docs/graph/overview)
- [Google Cloud — `Spanner Graph` Product Highlights (`ISO GQL`, Vector/Full-Text Search, `GraphRAG`)](https://cloud.google.com/products/spanner/graph)
