# Distributed SQL Transaction Protocols: Raft vs. Paxos, HLC vs. TrueTime, Parallel Commits & Async Commit

- **Status:** `Deep Research Complete (r2)`
- **Category:** `topic-concept`
- **Lane:** `lane-4 (databases-authz-infra)`
- **Tracking Issue(s):** `#20785`, `#27667`
- **Related Entries:** [`tidb-pd-tso-percolator-transactions.md`](../software-tools/tidb-pd-tso-percolator-transactions.md), [`graph-sharding-100m-to-1b.md`](graph-sharding-100m-to-1b.md), [`hrana-sqlite-wal.md`](../protocols-standards/hrana-sqlite-wal.md), [`turso-libsql.md`](../software-tools/turso-libsql.md)
- **Last Updated:** `2026-12-21`
- **Next Refresh:** `2027-03-21`

## 1. Overview

Multi-shard distributed SQL databases — **Google Spanner**, **CockroachDB**, **YugabyteDB**, and **TiDB** — all replicate shards with consensus (Multi-Paxos or Raft) and layer distributed MVCC transactions on top. Yet their **time-ordering mechanism** (atomic-clock TrueTime vs. decentralized Hybrid Logical Clocks vs. centralized Timestamp Oracle) and **atomic commit protocol** (classic 2PC vs. Parallel Commits vs. Percolator Async Commit / 1PC) produce fundamentally different latency profiles, clock-skew failure modes, and multi-region operational trade-offs.

## 2. Architecture, Mechanics & Protocol Comparison

| System             | Consensus             | Time Source                                                                       | Distributed Commit Protocol                                                             | Default Isolation                                                     | Lock-Free / Follower Reads                            |
| :----------------- | :-------------------- | :-------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------- | :-------------------------------------------------------------------- | :---------------------------------------------------- |
| **Google Spanner** | Multi-Paxos per split | **TrueTime** (GPS + atomic clocks, bounded uncertainty $\epsilon < 10\text{ ms}$) | 2PC + **Commit Wait** (`TT.after(s)`)                                                   | External consistency (strict serializable)                            | Lock-free snapshot reads & stale reads on any replica |
| **CockroachDB**    | Multi-Raft per range  | **HLC** (wall clock + logical counter, max offset bound)                          | **Parallel Commits** (`STAGING` txn record + pipelined write intents = 1 consensus RTT) | `SERIALIZABLE` (optional `READ COMMITTED`)                            | Follower reads at/below **closed timestamps**         |
| **YugabyteDB**     | Multi-Raft per tablet | **Hybrid Time (HLC)**                                                             | Distributed 2PC with **provisional records** in separate RocksDB + txn status tablet    | `SNAPSHOT` (PG `REPEATABLE READ` / `READ COMMITTED`) & `SERIALIZABLE` | Read-from-followers via safe time                     |
| **TiDB / TiKV**    | Multi-Raft per Region | **Placement Driver (PD) TSO** (centralized monotonic timestamp oracle)            | **Percolator 2PC**, optimized with **Async Commit** & single-Region **1PC**             | `SNAPSHOT ISOLATION` (pessimistic default)                            | Follower reads / stale reads (`tidb_snapshot`)        |

### 2.1 Google Spanner: TrueTime & Commit Wait

- **External consistency**: Spanner guarantees that if transaction $T_2$ starts after $T_1$ commits in real time, $T_2$'s commit timestamp is strictly greater than $T_1$'s. It enforces this via **Commit Wait**: the coordinator delays releasing locks and returning to the client until `TT.after(s_i)` is true, overlapping that few-millisecond wait with Paxos replication ([Spanner OSDI 2012](https://static.googleusercontent.com/media/research.google.com/en//archive/spanner-osdi2012.pdf), [Spanner TrueTime Docs](https://docs.cloud.google.com/spanner/docs/true-time-external-consistency)).
- **Lock-free read-only transactions**: Because TrueTime bounds global clock uncertainty, read-only transactions pick a snapshot timestamp `s_read` and execute without acquiring locks or running a commit phase, serving strong or stale reads from any sufficiently up-to-date replica ([Spanner Transactions Overview](https://docs.cloud.google.com/spanner/docs/transactions)). Read-write transactions use row-and-column locks with **wound-wait** deadlock prevention (older transactions abort younger ones).

### 2.2 CockroachDB: HLC, Parallel Commits & Closed Timestamps

- **Parallel Commits**: Classic distributed 2PC needs two sequential consensus rounds (replicate intents, then commit the transaction record). CockroachDB pipelines write intents and writes the transaction record in `STAGING` state (containing the list of in-flight intent keys) _in parallel_ with the writes. Once all in-flight writes and the `STAGING` record succeed, the transaction is implicitly committed and returns to the client in **1 consensus RTT** instead of 2; finalizing `COMMITTED` and resolving intents happens asynchronously ([CockroachDB Transaction Layer Docs](https://docs.cockroachlabs.com/docs/stable/architecture/transaction-layer)).
- **Closed timestamps & follower reads**: Each range leaseholder continuously advances a **closed timestamp** — a timestamp below which it promises no future writes will be accepted — and propagates it to followers. Followers can serve historical/bounded-staleness reads at or below the closed timestamp without contacting the leaseholder.
- **Read-refreshing & uncertainty restarts**: Without atomic clocks, if a reader encounters a write within its HLC uncertainty window (`[read_ts, read_ts + max_offset]`), CockroachDB must push its timestamp and refresh/restart the read under `SERIALIZABLE` isolation.

### 2.3 YugabyteDB: Hybrid Time & Provisional Records

- **Separate RocksDB for provisional records**: YugabyteDB stores uncommitted writes as **provisional records** (carrying `WeakSIWrite`/`StrongSIWrite` locks and a provisional hybrid timestamp) in a dedicated RocksDB instance separate from regular committed MVCC data, allowing distinct compaction and flush policies ([YugabyteDB Distributed Transactions Docs](https://docs.yugabyte.com/stable/architecture/transactions/distributed-txns/)).
- **Transaction status tablet**: A chosen status tablet records `pending`, `committed` (with a single final commit hybrid timestamp and list of participating tablets), or `aborted`. Once committed on the status tablet's Raft group, provisional records become immediately visible ("read your own writes") and are cleaned up asynchronously ([YugabyteDB Transactional I/O Path](https://docs.yugabyte.com/stable/architecture/transactions/transactional-io-path/)).
- **Clock skew caveat**: Under conflicting concurrent updates, conflict resolution depends on maximum cluster clock skew, which can increase transaction restarts or latency when NTP/Chrony drifts ([YugabyteDB Transactions Overview](https://docs.yugabyte.com/stable/architecture/transactions/transactions-overview/)).

### 2.4 TiDB: Placement Driver TSO, Async Commit & 1PC

- **Centralized TSO**: TiDB avoids HLC uncertainty restarts by obtaining globally unique, monotonically increasing timestamps from the **Placement Driver (PD) TimeStamp Oracle (TSO)** ([TiDB TSO Docs](https://docs.pingcap.com/tidb/stable/tso/)).
- **Async Commit & 1PC**: Classic Percolator 2PC requires two TSO RPCs (`start_ts` + `commit_ts`) and two write rounds (Prewrite + Commit). TiDB's **Async Commit** computes `min_commit_ts` during Prewrite and returns success to the client as soon as Prewrite succeeds, committing secondary keys asynchronously; for single-Region transactions, **1PC** collapses Prewrite and Commit into a single Raft round and skips the commit phase entirely ([TiDB Latency Breakdown](https://docs.pingcap.com/tidb/stable/latency-breakdown/)).

## 3. Failure Modes & Design Trade-Offs

1. **Cross-region TSO bottleneck (TiDB)**: A single active PD leader allocates TSOs. In geo-distributed clusters, every transaction pays a WAN RTT to the PD leader unless local TSO / stale reads are used ([TiDB Best Practices](https://docs.pingcap.com/best-practices/best-practices-on-public-cloud/)).
2. **Clock-skew crash/restart storms (CockroachDB & YugabyteDB)**: If NTP/Chrony drifts beyond the configured max clock offset (e.g., 250–500 ms), CockroachDB nodes intentionally self-terminate to preserve serializability, and YugabyteDB suffers elevated uncertainty/conflict restarts.
3. **Commit-wait latency floor (Spanner)**: Even when TrueTime uncertainty is small ($< 10\text{ ms}$), write commits cannot finish faster than the uncertainty interval; however, overlapping commit wait with cross-AZ Paxos RTT hides most of the penalty.
4. **Provisional-record / intent cleanup debt**: If a transaction coordinator crashes mid-flight, subsequent readers hitting unresolved write intents (CockroachDB) or provisional records (YugabyteDB) pay an extra RPC to the transaction status record and may wait for heartbeat expiration before aborting the dead transaction.

## 4. Cross-Platform, Wasm & Android Implications

- **Clients & Edge Workers**: Wasm/Cloudflare Workers and Android clients should never hold long-lived interactive SQL transactions open across WAN links (which holds locks/intents and amplifies abort rates). Instead, use **single-statement or short batched RPCs** to a regional transaction coordinator, and use **bounded-staleness follower reads** (closed timestamps / `AS OF SYSTEM TIME` / Spanner stale reads) for read-heavy edge queries.
- **Local-first pairing**: Edge SQLite/libSQL replicas ([`turso-libsql.md`](../software-tools/turso-libsql.md), [`hrana-sqlite-wal.md`](../protocols-standards/hrana-sqlite-wal.md)) achieve `< 1 ms` local reads with zero consensus RTT, making distributed SQL worthwhile only when **multi-shard, multi-region strongly consistent writes** are genuinely required.

## 5. Evidence Quality & Source Separation

- **Verified facts**: Spanner TrueTime/commit wait/wound-wait, CockroachDB Parallel Commits (`STAGING` record) and closed timestamps, YugabyteDB separate provisional-record RocksDB and status tablet lifecycle, and TiDB PD TSO / Async Commit / 1PC latency phases are directly verified from official architecture documentation and the OSDI 2012 Spanner paper.
- **Comparative synthesis**: Choosing between HLC, TSO, and TrueTime depends on deployment topology (single-region vs. global multi-region) and workload read/write contention; exact p99 figures require TPC-C / YCSB runs on target hardware.

## 6. Related Entities for Recursive Discovery

- [`tidb-pd-tso-percolator-transactions.md`](../software-tools/tidb-pd-tso-percolator-transactions.md) — Deep dive into TiDB's PD TSO, Async Commit, and 1PC mechanics.
- [`authz-check-latency-budgets-edge-caching.md`](authz-check-latency-budgets-edge-caching.md) — How Spanner/CockroachDB/PostgreSQL snapshot revisions power Zanzibar/SpiceDB `ZedToken` consistency.
- **Deterministic Databases (Calvin / Fauna-style sequenced logs)** — Eliminating 2PC by ordering transactions before execution.

## Supplemental: Relevance to `developing-today/code`

- **`id` & `Super` storage boundary**: Keep latency-sensitive per-tenant/per-room state on Turso/libSQL or Cloudflare Durable Objects SQLite where single-writer locality gives `< 1 ms` reads, and reserve multi-shard distributed SQL (CockroachDB/YugabyteDB/Spanner) strictly for globally consistent control-plane metadata or ReBAC backing datastores (such as SpiceDB over CockroachDB/Spanner).
- **Clock hygiene on `Fleet`**: Any self-hosted CockroachDB or YugabyteDB cluster on Talos/bare metal requires strict Chrony/PTP monitoring with alerting well below the max-offset kill threshold.

## 7. Primary Citations & Links

- [Transaction Layer — CockroachDB Docs](https://docs.cockroachlabs.com/docs/stable/architecture/transaction-layer)
- [TrueTime and External Consistency — Google Cloud Spanner Docs](https://docs.cloud.google.com/spanner/docs/true-time-external-consistency)
- [Transactions Overview — Google Cloud Spanner Docs](https://docs.cloud.google.com/spanner/docs/transactions)
- [Spanner: Google's Globally-Distributed Database (OSDI 2012)](https://static.googleusercontent.com/media/research.google.com/en//archive/spanner-osdi2012.pdf)
- [Distributed Transactions — YugabyteDB Docs](https://docs.yugabyte.com/stable/architecture/transactions/distributed-txns/)
- [Transactional I/O Path — YugabyteDB Docs](https://docs.yugabyte.com/stable/architecture/transactions/transactional-io-path/)
- [TimeStamp Oracle (TSO) in TiDB — PingCAP Docs](https://docs.pingcap.com/tidb/stable/tso/)
- [Latency Breakdown — TiDB Docs](https://docs.pingcap.com/tidb/stable/latency-breakdown/)
