---
slug: yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026
title: "YugabyteDB (v2025.2 LTS & v2026.1 STS, Dec 2025 – Jun 2026): Multi-Shard YSQL, DocDB Raft Hardening, YbHnsw BFS Vector Indexing & xCluster DR"
category: databases-authz-infra
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - yugabytedb-2025-2-lts-vs-cockroachdb-and-spanner-for-fleet.md
  - neo4j-2025-2026-calver-cypher-25-infinigraph-property-sharding-gql-pbac-and-cypher-debugger-2026.md
---

# `YugabyteDB` (`v2025.2` LTS & `v2026.1` STS, Dec 2025 – Jun 2026): Multi-Shard `YSQL`, `DocDB` Raft Hardening, `YbHnsw` BFS Vector Indexing & `xCluster` DR

## Summary

As an open-source, PostgreSQL-compatible (`YSQL`) multi-shard distributed SQL database built on a Raft + RocksDB storage layer (`DocDB`), **`YugabyteDB`** (`v2025.2 LTS`, Dec 11, 2025, supported to Dec 2027; `v2026.1 STS`, Jun 29, 2026) is the primary self-hosted alternative to `CockroachDB` and `Google Cloud Spanner`. Its 2025–2026 releases focus heavily on **`YbHnsw` vector search** (BFS reordering cutting latency up to `26%`), **master-leader offload** during connection storms (`yb_enable_stale_catalog_prefetch`), **`xCluster` DR** with automatic DDL + vector-index replication, and Raft/tablet-split safety.

## Architecture & Key Capabilities

- **Release Cadence (`docs.yugabyte.com`)**:
  - **`v2025.2 LTS`** (Dec 11, 2025; maintenance to Dec 11, 2027, EOL Jun 11, 2028) and **`v2026.1 STS`** (Jun 29, 2026; maintenance to Jun 29, 2027).
- **`DocDB` Raft & Vector Indexing (`v2025.2`–`v2026.1`)**:
  - **BFS `YbHnsw` Vector Indexing (`#35209`)**: Reorders `YbHnsw` vectors in breadth-first search order to reduce disk blocks accessed during search, cutting vector query latency by up to **`26%`**; caps mutable/compaction chunk memory (`#35127`), allocates L0 vector storage in small segments (`#31838`), and inherits base-table tablespaces in `v2026.1` (`#32322`).
  - **Operational Hardening**: Asynchronous tablet snapshot directory deletion (`#32817`, preventing Raft apply stalls), automatic rejection of replica placement leaving `< 5%` free disk (`#33585`), per-master Raft lag visibility in `yb-admin list_all_masters` (`#28675`), and `yb-admin are_nodes_safe_to_take_down` quorum checks (`#28020`).
- **`YSQL` & `xCluster` Disaster Recovery**:
  - Protects `yb-master` during connection storms via default-on `yb_enable_stale_catalog_prefetch` (`#34309`) and tserver auth-catalog caching (`#32063`).
  - `xCluster` aligns vector reverse-mappings with hybrid time (`#32556`), ensures copartitioned vector indexes finish building before DDL commit (`#34298`), and replays automatic DDL with full `search_path` (`#34192`).
  - `v2026.1` fixes `FOR UPDATE SKIP LOCKED` over-locking (`#32001`), `RLS` merge-scan edge cases (`#32732`), and makes index backfill fail loudly with `Snapshot too old` instead of silently producing corrupt indexes (`#32560`).

## Design Trade-Offs & Failure Modes

- **Tablet-Split & Upgrade Complexity**: Release notes across `2025.1`–`2026.1` show recurring distributed-systems edge cases (follower data-loss prevention during tablet splits `#30117`/`#30555`, `sequences_data` PITR compaction loops `#35445`, intents-DB flush deadlocks `#34488`)—reinforcing why production clusters should pin to **`LTS` (`v2025.2`)** rather than `STS` unless a specific fix is needed.
- **PostgreSQL Fork Lag vs. Vanilla Postgres**: Reusing the PostgreSQL query layer yields much deeper PG compatibility than CockroachDB's rewrite, but still lags upstream PostgreSQL major versions and requires Yugabyte-aware operational tuning (`yb-master` + `yb-tserver`).

## Concrete Relevance to `developing-today/code`

- **Self-Hosted Distributed SQL**: Compare **[`YugabyteDB v2025.2 LTS` vs. `CockroachDB` and `Google Cloud Spanner` for `Fleet` and `Super`](yugabytedb-2025-2-lts-vs-cockroachdb-and-spanner-for-fleet.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `v2025.2 LTS` (Dec 11, 2025; EOL Jun 11, 2028) and `v2026.1 STS` (Jun 29, 2026) dates, `YbHnsw` BFS reordering (`#35209`, up to `26%` latency reduction), async snapshot deletion (`#32817`), `< 5%` disk placement guard (`#33585`), `yb_enable_stale_catalog_prefetch` (`#34309`), `xCluster` hybrid-time vector/DDL fixes (`#32556`, `#34298`, `#34192`), and `v2026.1` `SKIP LOCKED` (`#32001`) / `Snapshot too old` (`#32560`) fixes are verified directly from `docs.yugabyte.com`.

## Primary Citations

- [YugabyteDB Docs — Official Release Schedule (`v2025.2 LTS`, `v2026.1 STS`)](https://docs.yugabyte.com/stable/releases/ybdb-releases/)
- [YugabyteDB Docs — `v2025.2 LTS` Release Notes (`DocDB`, `YbHnsw`, `xCluster`, `YSQL`)](https://docs.yugabyte.com/stable/releases/ybdb-releases/v2025.2/)
- [YugabyteDB Docs — `v2026.1 STS` Release Notes (`YSQL`, `SKIP LOCKED`, `RLS`, Vector Tablespaces)](https://docs.yugabyte.com/stable/releases/ybdb-releases/v2026.1/)
- [YugabyteDB Docs — `v2025.1 STS` Release Notes (`are_nodes_safe_to_take_down`, Tablet Split MVCC)](https://docs.yugabyte.com/stable/releases/ybdb-releases/v2025.1/)
