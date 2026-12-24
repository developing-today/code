---
slug: spanner-graph-gql-vs-self-hosted-graph-for-atlas-and-fleet
title: "Comparing Google Cloud Spanner Graph (ISO GQL) vs. Self-Hosted Graph & SpiceDB for Atlas and Fleet"
category: databases-authz-infra
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md
---

# Comparing `Google Cloud Spanner Graph` (`ISO GQL`) vs. Self-Hosted Graph & `SpiceDB` for `Atlas` and `Fleet`

## Starter Summary

Applies [`Google Cloud Spanner Graph`'s `ISO GQL` + SQL + vector/full-text model and its Enterprise-edition / non-PostgreSQL constraints](google-cloud-spanner-graph-iso-gql-2025-2026-multi-shard-property-graph-sql-interop-vector-fulltext-and-enterprise-edition-constraints-2026.md) to `Atlas` and `Fleet` relationship queries.

## Key Questions for `r2` Promotion

1. **Cost vs. GCP Credits**: Price Spanner Enterprise edition node-hours against GCP credit budgets vs. self-hosted `PostgreSQL`/`SpiceDB`.
2. **Dialect Lock-In**: Assess GoogleSQL-only driver impact on Rust crates.

## Primary Citations

- [Google Cloud Docs — `Spanner Graph` Overview](https://docs.cloud.google.com/spanner/docs/graph/overview)
