---
slug: cockroachdb-lts-vs-innovation-and-cspann-vector-eval-for-super
title: "Evaluating CockroachDB LTS (v25.4+) & C-SPANN Prefix-Partitioned Vector Search for Super & SpiceDB"
category: databases-authz-infra
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md
---

# Evaluating `CockroachDB` LTS (`v25.4+`) & `C-SPANN` Prefix-Partitioned Vector Search for `Super` & `SpiceDB`

## Starter Summary

Applies [`CockroachDB v25.2`/`v25.4` LTS, `v26.1` FIPS 140-3, and `C-SPANN` distributed vector indexing](cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md) to `Super`'s multi-tenant SQL + embedding store and `SpiceDB` backing datastore.

## Key Questions for `r2` Promotion

1. **Recall & Latency**: Benchmark `C-SPANN` prefix-partitioned recall/p99 vs. `PostgreSQL` + `pgvector` on `Super` datasets.
2. **Release Policy**: Standardize on LTS tracks (`v25.4+`) to avoid 6-month Innovation EOL churn.

## Primary Citations

- [Cockroach Labs Blog — `C-SPANN` Real-Time Vector Indexing](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)
