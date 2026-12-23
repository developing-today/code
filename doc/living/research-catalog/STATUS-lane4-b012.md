# Research Library Status Tracker — Lane 4 (Databases, AuthZ & Infra) — Batch 012

- **Batch ID:** `research-library-lane4-b012-v1`
- **Lane:** `lane-4 (databases-authz-infra)`
- **Base Commit:** `b0cebb87c11bc7967a2f7fa1b2d590ae2394aaf5` (`origin/main`)
- **Tracking Epic:** `Refs #20785`
- **Last Updated (UTC):** `2026-12-21T11:05:00Z`
- **Verification:** `compiled_by_producer: false` (`statically_audited_only` — docs-only batch; 0 broken relative links, clean `git diff --cached --check`, clean `git apply --check`)

## Completed & Added Items (Batch 012)

| slug | category | lane | status | last_researched_at | next_refresh_at | related_items | issue/PR link | key takeaways | gaps |
| :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- | :--- |
| `linbit-linstor-drbd-reactor-nvme-of-ha` | `software-tool` | `lane-4` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`linstor-backup-shipping-s3-r2-snapshots.md`](software-tools/linstor-backup-shipping-s3-r2-snapshots.md), [`turso-libsql.md`](software-tools/turso-libsql.md) | `Refs #20785` | `drbd-reactor` binds failover directly to DRBD 9 kernel quorum without Pacemaker/Corosync; LINSTOR Gateway exports HA NVMe-oF/TCP; data remains readable by standard Linux tools. | Hardware NVMe-oF failover p99 benchmarks on `Fleet`; controller passphrase auto-unlock design. |
| `distributed-sql-transaction-protocols-raft-paxos-hlc` | `topic-concept` | `lane-4` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`tidb-pd-tso-percolator-transactions.md`](software-tools/tidb-pd-tso-percolator-transactions.md), [`graph-sharding-100m-to-1b.md`](topics-concepts/graph-sharding-100m-to-1b.md), [`hrana-sqlite-wal.md`](protocols-standards/hrana-sqlite-wal.md) | `Refs #20785`, `#27667` | Parallel Commits (1-RTT `STAGING`) + closed timestamps (CRDB), TrueTime commit wait + lock-free RO reads (Spanner), provisional RocksDB (YugabyteDB), and PD TSO + Async Commit/1PC (TiDB) each trade clock/WAN RTT differently. | Quantitative YCSB/TPC-C comparison across Talos bare-metal nodes; deterministic DBs (Calvin). |
| `authz-check-latency-budgets-edge-caching` | `topic-concept` | `lane-4` | `r2-complete` | `2026-12-21` | `2027-03-21` | [`spicedb-materialize-precomputed-permissions.md`](software-tools/spicedb-materialize-precomputed-permissions.md), [`latency-ladder.md`](crosscutting/latency-ladder.md), [`security-fail-closed-jurisdictions.md`](crosscutting/security-fail-closed-jurisdictions.md) | `Refs #20785`, `#27692` | Storing `ZedToken` (`varchar(1024)`) with resources + `at_least_as_fresh` prevents New Enemy while keeping cache hits; consistent-hash gRPC dispatch + deduplication cuts hot-key compute up to 40%. | End-to-end SpiceDB + Cloudflare Worker `ZedToken` propagation prototype; OpenFGA cache comparison. |
| `linstor-backup-shipping-s3-r2-snapshots` | `software-tool` | `lane-4` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`linbit-linstor-drbd-reactor-nvme-of-ha.md`](software-tools/linbit-linstor-drbd-reactor-nvme-of-ha.md), [`declarative-cf-turso-deploy.md`](crosscutting/declarative-cf-turso-deploy.md) | `Refs #20785` | Native `thin-send-recv` / `zfs send` incremental snapshot shipping to S3/R2 decouples DR from active DRBD I/O. | Cloudflare R2 S3-API compatibility test; restore RTO measurement. |
| `tidb-pd-tso-percolator-transactions` | `software-tool` | `lane-4` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`distributed-sql-transaction-protocols-raft-paxos-hlc.md`](topics-concepts/distributed-sql-transaction-protocols-raft-paxos-hlc.md) | `Refs #20785` | PD TSO eliminates HLC clock-skew restarts; Async Commit & 1PC remove blocking 2PC commit phase. | Multi-region Local TSO latency; PD leader failover pause; TiFlash HTAP isolation. |
| `spicedb-materialize-precomputed-permissions` | `software-tool` | `lane-4` | `r1-starter` | `2026-12-21` | `2027-03-21` | [`authz-check-latency-budgets-edge-caching.md`](topics-concepts/authz-check-latency-budgets-edge-caching.md) | `Refs #20785` | Precomputes wide-arrow & deep-graph ReBAC subqueries off the read hot path. | IVM storage amplification; licensing/self-hosting scope vs. open-source SpiceDB. |

## Recursively Queued Next-Batch Candidates (Lane 4)

- `linstor-backup-shipping-s3-r2-snapshots` (upgrade `r1` → `r2` with R2 compatibility & automated passphrase unlock)
- `tidb-pd-tso-percolator-transactions` (upgrade `r1` → `r2` with Local TSO & PD failover analysis)
- `spicedb-materialize-precomputed-permissions` (upgrade `r1` → `r2` with IVM vs. Google Zanzibar Leopard index)
- `nvme-of-tcp-ana-multipath-linux` (new `r1`/`r2` — Linux `nvmet-tcp` & ANA multipath failover with LINSTOR Gateway)
- `deterministic-databases-calvin-sequenced-logs` (new `r1`/`r2` — Calvin-style deterministic execution vs. 2PC/Raft)
