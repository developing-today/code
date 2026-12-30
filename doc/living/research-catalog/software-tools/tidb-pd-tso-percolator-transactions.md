# TiDB Placement Driver (PD) TSO, Async Commit & 1PC Percolator Transactions

- **Status:** `Starter Draft — Pending Dedicated Research Run (r1)`
- **Category:** `software-tool`
- **Lane:** `lane-4 (databases-authz-infra)`
- **Tracking Issue(s):** `#20785`
- **Related Entries:** [`distributed-sql-transaction-protocols-raft-paxos-hlc.md`](../topics-concepts/distributed-sql-transaction-protocols-raft-paxos-hlc.md), [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

TiDB implements Google Percolator-style distributed transactions over TiKV Raft Regions using a centralized **Placement Driver (PD) TimeStamp Oracle (TSO)** for global monotonic timestamps, eliminating HLC clock-skew restarts while optimizing commit latency via **Async Commit** and single-Region **1PC** ([TiDB TSO Docs](https://docs.pingcap.com/tidb/stable/tso/), [TiDB Latency Breakdown](https://docs.pingcap.com/tidb/stable/latency-breakdown/)).

## 2. Architecture / Mechanics (Starter Summary)

- **PD TSO**: Allocates monotonically increasing physical+logical timestamps over gRPC; single active PD leader handles TSO allocation and Region scheduling ([TiDB Best Practices](https://docs.pingcap.com/best-practices/best-practices-on-public-cloud/)).
- **Async Commit & 1PC**: Eliminates the blocking second-phase commit wait on the client critical path (`Get_latest_ts_time` + `Prewrite_time` only) and collapses single-Region writes into a single Raft round ([TiDB Latency Breakdown](https://docs.pingcap.com/tidb/stable/latency-breakdown/)).
- **Pending deep research**: Local TSO in multi-region deployments, PD failover pause duration, pessimistic vs. optimistic lock contention under hot keys, and TiFlash HTAP isolation.

## 3. Related Entities & Relevance to `developing-today/code`

- Complements [`distributed-sql-transaction-protocols-raft-paxos-hlc.md`](../topics-concepts/distributed-sql-transaction-protocols-raft-paxos-hlc.md) as the Apache-2.0 MySQL-compatible reference point against CockroachDB, Spanner, and YugabyteDB.

## 4. Primary Citations & Links

- [TimeStamp Oracle (TSO) in TiDB — PingCAP Docs](https://docs.pingcap.com/tidb/stable/tso/)
- [Latency Breakdown — TiDB Docs](https://docs.pingcap.com/tidb/stable/latency-breakdown/)
- [Best Practices for Deploying TiDB on Public Cloud — PingCAP Docs](https://docs.pingcap.com/best-practices/best-practices-on-public-cloud/)
