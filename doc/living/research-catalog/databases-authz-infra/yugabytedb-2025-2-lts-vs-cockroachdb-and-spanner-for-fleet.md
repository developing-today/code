---
slug: yugabytedb-2025-2-lts-vs-cockroachdb-and-spanner-for-fleet
title: "Comparing YugabyteDB v2025.2 LTS vs. CockroachDB & Spanner for Self-Hosted Fleet SQL"
category: databases-authz-infra
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md
---

# Comparing `YugabyteDB v2025.2` LTS vs. `CockroachDB` & `Spanner` for Self-Hosted `Fleet` SQL

## Starter Summary

Applies [`YugabyteDB v2025.2 LTS` & `v2026.1 STS` (`YSQL`, `DocDB`, `YbHnsw` BFS vectors, `xCluster` DR)](yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md) to evaluate an open-source self-hosted distributed SQL option for `Fleet` & `Super`.

## Key Questions for `r2` Promotion

1. **Homelab Footprint**: Measure `yb-master` + `yb-tserver` minimum RAM/NVMe usage on Talos/LINSTOR vs. single-region PostgreSQL + `Spanner` (GCP credits).
2. **`YbHnsw` vs. `pgvector`**: Benchmark `YbHnsw` BFS vector latency against `pgvector` on `Super` embedding workloads.

## Primary Citations

- [YugabyteDB Docs — `v2025.2 LTS` Release Notes](https://docs.yugabyte.com/stable/releases/ybdb-releases/v2025.2/)
