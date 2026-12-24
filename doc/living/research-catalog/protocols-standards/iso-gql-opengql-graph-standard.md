---
slug: iso-gql-opengql-graph-standard
title: "ISO/IEC 39075 GQL (Graph Query Language) & OpenGQL Adoption Across Graph Databases"
category: protocols-standards
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - ../software-tools/surrealdb-33-iso-gql-pgwire-graph-2026.md
  - ../topics-concepts/graph-sharding-100m-to-1b.md
---

# ISO/IEC 39075 GQL (Graph Query Language) & OpenGQL Adoption Across Graph Databases

## Starter Summary

**ISO/IEC 39075 (GQL)** is the international standard property-graph query language (built on Cypher, G-CORE, and PGQL heritage), now shipping by default in engines such as [SurrealDB 3.3](../software-tools/surrealdb-33-iso-gql-pgwire-graph-2026.md) (over HTTP, RPC, MCP, and `pgwire`) alongside Google Spanner Graph and Neo4j.

## Key Questions for `r2` Promotion

1. **Conformance Matrix**: Which GQL clauses (path patterns, quantifiers, graph types/schemas, linear query composition, DML mutations) are consistently implemented across SurrealDB `3.3`, Spanner Graph, and Neo4j vs. vendor-specific?
2. **Wire Protocol & Parameterization**: How do `pgwire` and gRPC transports encode typed graph paths/edges and prevent query injection across GQL clients?
3. **Relevance to `id-graph-v1`**: Should `id`'s graph query layer adopt a GQL-aligned subset for portability?

## Primary Citations

- [SurrealDB 3.3 Release Notes (Default ISO GQL)](https://surrealdb.com/releases/3.3)
