---
slug: cockroachdb-v254-c-spann-vector-and-rls-vs-pgvector-for-super
title: "Comparing CockroachDB v25.4 LTS (C-SPANN Vector + RLS) vs. CloudNativePG + pgvector for Super"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - cockroachdb-v252-to-v254-lts-and-v261-2025-2026-c-spann-rabitq-vector-indexing-rls-and-buffered-writes-2026.md
---

# Comparing `CockroachDB v25.4` LTS (`C-SPANN` Vector + RLS) vs. `CloudNativePG` + `pgvector` for `Super`

## Starter Summary

Compares [`CockroachDB v25.4` LTS (`C-SPANN` + `RaBitQ` distributed vector indexing & GA RLS)](cockroachdb-v252-to-v254-lts-and-v261-2025-2026-c-spann-rabitq-vector-indexing-rls-and-buffered-writes-2026.md) against self-hosted `CloudNativePG` + `pgvector` for `Super`'s multi-tenant storage and semantic search.

## Key Questions for `r2` Promotion

1. **License & Scale Threshold**: Define the exact vector/tenant scale where `C-SPANN` + multi-region Raft justifies CockroachDB licensing over `CloudNativePG`.
2. **Recall@10 & Latency**: Benchmark `C-SPANN` (`RaBitQ`) vs. `pgvector` HNSW on `1M`–`10M` embeddings.

## Primary Citations

- [CockroachDB Docs — `v25.4` LTS Release Notes](https://docs.cockroachlabs.com/docs/releases/v25.4)
