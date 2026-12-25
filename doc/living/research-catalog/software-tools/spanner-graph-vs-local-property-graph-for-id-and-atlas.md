---
slug: spanner-graph-vs-local-property-graph-for-id-and-atlas
title: "Spanner Graph (ISO GQL) vs. Local Embedded Graph Engines (Post-Kuzu Archive) for id & Atlas"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - spanner-graph-algorithms-iso-gql-and-bigquery-graph-ga-2026.md
---

# `Spanner Graph` (`ISO GQL`) vs. Local Embedded Graph Engines (Post-`Kuzu` Archive) for `id` & `Atlas`

## Starter Summary

Evaluates using [`Spanner Graph` (`ISO GQL`)](spanner-graph-algorithms-iso-gql-and-bigquery-graph-ga-2026.md) on GCP vs. SQLite/Turso relational-graph projections locally after Apple's October 2025 archiving of `Kuzu`.

## Key Questions for `r2` Promotion

1. **Local-First Graph Sync**: How cleanly do SQLite recursive CTEs / `SQL/PGQ` views mirror `Spanner Graph` schemas?
2. **Cost Floor**: Evaluate Spanner granular instances under Google AI Ultra GCP credits vs. self-hosted alternatives.

## Primary Citations

- [Google Cloud Blog — `Spanner Graph` Algorithms (Jun 2, 2026)](https://cloud.google.com/blog/products/databases/introducing-spanner-graph-algorithms)
