---
slug: spanner-graph-iso-gql-and-gcp-credits-evaluation-for-id-and-super
title: "Evaluating Google Cloud Spanner Graph (ISO GQL) with GCP Credits for Unified Graph & AuthZ Workloads"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - google-cloud-spanner-graph-iso-gql-2025-to-nov-2026-path-patterns-graphrag-and-querydata-nl-to-gql-2026.md
---

# Evaluating `Google Cloud Spanner Graph` (`ISO GQL`) with GCP Credits for Unified Graph & AuthZ Workloads

## Starter Summary

Assesses [`Google Cloud Spanner Graph` (`ISO GQL`, `IS_ACYCLIC`, `GraphRAG`, `QueryData` NL-to-GQL)](google-cloud-spanner-graph-iso-gql-2025-to-nov-2026-path-patterns-graphrag-and-querydata-nl-to-gql-2026.md) for non-agentic GCP-credit workloads in `id` and `Super`.

## Key Questions for `r2` Promotion

1. **Free-Tier / Processing-Unit Sizing**: Estimate monthly GCP credit burn for a 100-PU Spanner instance running relational + GQL graph queries.
2. **Emulator Parity**: Verify Spanner Emulator support for `ISO GQL` in local Nix dev shells.

## Primary Citations

- [Google Cloud Blog — `Spanner Graph` GA](https://cloud.google.com/blog/products/databases/spanner-graph-is-now-ga)
