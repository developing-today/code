---
slug: cockroachdb-cspann-prefix-partitioned-vectors-for-fleet-and-super
title: "Evaluating CockroachDB C-SPANN Prefix-Partitioned Vectors vs. Spanner ScaNN & pgvector for Fleet & Super"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - cockroachdb-252-to-253-cspann-vector-indexing-rabitq-buffered-writes-and-rls-2026.md
---

# Evaluating `CockroachDB` `C-SPANN` Prefix-Partitioned Vectors vs. `Spanner` `ScaNN` & `pgvector` for `Fleet` & `Super`

## Starter Summary

Compares [`CockroachDB` `C-SPANN` (`RaBitQ` + prefix-column tenant isolation)](cockroachdb-252-to-253-cspann-vector-indexing-rabitq-buffered-writes-and-rls-2026.md) against `Google Spanner` `ScaNN` and PostgreSQL `pgvector` for multi-tenant `Fleet`/`Super` RAG storage.

## Key Questions for `r2` Promotion

1. **License & Cost Floor**: Compare self-hosted PostgreSQL + `pgvector` vs. GCP-credit `Spanner` vs. CockroachDB Cloud Basic.
2. **Prefix-Column Recall**: Verify `recall@10` on sparse per-tenant vector partitions.

## Primary Citations

- [Cockroach Labs — `C-SPANN` Vector Indexing (Jun 23, 2025)](https://www.cockroachlabs.com/blog/cspann-real-time-indexing-billions-vectors/)
