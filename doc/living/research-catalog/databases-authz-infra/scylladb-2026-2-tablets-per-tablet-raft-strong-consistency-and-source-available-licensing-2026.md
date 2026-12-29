# ScyllaDB (`2025`–`2026.2`, 2026): Tablets Elastic Sharding, Per-Tablet Raft Strong Consistency & Source-Available Licensing

- **Slug**: `scylladb-2026-2-tablets-per-tablet-raft-strong-consistency-and-source-available-licensing-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`scylladb-tablets-and-per-tablet-raft-vs-cockroachdb-and-yugabyte-starter.md`](./scylladb-tablets-and-per-tablet-raft-vs-cockroachdb-and-yugabyte-starter.md), [`cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md`](./cockroachdb-252-254-lts-and-261-2025-2026-cspann-distributed-vector-index-go-125-fips-140-3-and-multi-family-isolation-fixes-2026.md), [`yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md`](./yugabytedb-2025-2-lts-and-2026-1-sts-ysql-docdb-ybhnsw-bfs-vectors-and-xcluster-dr-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

ScyllaDB originated as a C++ Seastar shard-per-core reimplementation of Apache Cassandra, pairing asynchronous I/O and shared-nothing CPU-core sharding with the CQL ecosystem ([SoftwareMill Sep 2026](https://softwaremill.com/scylladb-beyond-cassandra-tablets-raft/)). Across 2025 and 2026 (`2026.2`), ScyllaDB fundamentally moved past the legacy Cassandra vNode/Gossip ring architecture: **Group 0 Raft** now orders global schema and topology metadata on shard 0, **Tablets** dynamically split, merge, and migrate per-table token ranges across nodes and CPU shards, and **`2026.2`** introduced experimental **per-tablet Raft Strongly Consistent Tables** with follower-to-leader request forwarding (with leader-aware client drivers planned for `2026.3`) ([ScyllaDB Raft Strong Consistency, Jun 24, 2026](https://www.scylladb.com/2026/06/24/raft-strong-consistency/), [ScyllaDB Tablets FAQ, Jun 2025](https://www.scylladb.com/2025/06/24/scylladb-tablets-answering-your-top-questions/)). Critically for licensing evaluations, core ScyllaDB releases moved from AGPL open source to a **source-available** license ([SoftwareMill Sep 2026](https://softwaremill.com/scylladb-beyond-cassandra-tablets-raft/)).

## Architecture & Evolution

1. **Seastar Shard-Per-Core Execution**:
   - Each CPU core owns an independent shard with dedicated memory, storage queues, and network loops; cross-core communication is explicit message passing. Shard-aware and tablet-aware drivers route queries directly to the owning node and CPU core ([SoftwareMill Sep 2026](https://softwaremill.com/scylladb-beyond-cassandra-tablets-raft/)).
2. **From vNodes + Gossip to Group 0 Raft + Per-Table Tablets**:
   - Under legacy vNodes, all tables shared a single cluster-wide token ring ownership map. With **Tablets**, each table owns an independent set of token-range tablets (recommended target: ~100 tablets/shard via `enable_tablets` and `target_tablet_size_in_bytes`). Small tables keep few tablets while multi-terabyte tables split and migrate tablets across shards or newly added nodes in parallel ([ScyllaDB Tablets FAQ](https://www.scylladb.com/2025/06/24/scylladb-tablets-answering-your-top-questions/), [SoftwareMill Sep 2026](https://softwaremill.com/scylladb-beyond-cassandra-tablets-raft/)).
   - **Group 0 Raft** runs on shard 0 to strictly serialize schema and topology changes, replacing error-prone Gossip convergence ([ScyllaDB Raft Strong Consistency](https://www.scylladb.com/2026/06/24/raft-strong-consistency/)).
3. **Per-Tablet Raft Strong Consistency (`2026.2` Experimental)**:
   - Rather than routing all user writes through one global Raft group, `2026.2` assigns an independent Raft consensus group per tablet so unrelated key ranges execute concurrently.
   - In `2026.2`, if a client hits a follower replica, the follower forwards the request to the tablet's Raft leader, which validates leadership, commits/reads against the Raft log, and returns the result. **`2026.3`** plans **leader-aware drivers** so responses piggyback leader identity and subsequent requests eliminate the extra forwarding hop ([ScyllaDB Raft Strong Consistency](https://www.scylladb.com/2026/06/24/raft-strong-consistency/)).
4. **Dual API Surface (CQL + Alternator)**:
   - Beyond CQL, **Alternator** exposes a DynamoDB-compatible HTTP API backed by the same Seastar engine ([SoftwareMill Sep 2026](https://softwaremill.com/scylladb-beyond-cassandra-tablets-raft/)).

## Design Trade-Offs & Failure Modes

| Dimension    | ScyllaDB (`2026.2` Tablets + Raft)                                  | CockroachDB / YugabyteDB                               | Trade-Off                                                                                |
| :----------- | :------------------------------------------------------------------ | :----------------------------------------------------- | :--------------------------------------------------------------------------------------- |
| Data model   | Wide-column CQL + Alternator (DynamoDB API)                         | Distributed SQL (PostgreSQL wire)                      | ScyllaDB trades relational joins/multi-row ACID SQL for raw shard-per-core throughput    |
| Consistency  | Multi-consistency (tunable eventual + experimental per-tablet Raft) | Serializable / Snapshot Isolation SQL by default       | Lets teams mix eventual high-volume tables and strongly consistent tables in one cluster |
| Scaling unit | Per-table tablets (parallel node add/remove)                        | Raft ranges / DocDB tablets                            | Online vNode-to-Tablet migration still experimental in `2026.2`                          |
| Licensing    | Core releases now **source-available** (formerly AGPL)              | CockroachDB BSL/enterprise; YugabyteDB Apache-2.0 core | Source-available license restricts managed-service/redistribution use cases              |

### Key Failure Modes

- **Hot Single-Partition Bottleneck**: A single CQL partition always lives inside one tablet. Tablet splitting divides _ranges of partitions_, never the contents of a single oversized or hot partition—poor partition-key design still saturates one shard ([SoftwareMill Sep 2026](https://softwaremill.com/scylladb-beyond-cassandra-tablets-raft/)).
- **Experimental Strong Consistency & Forwarding Hop (`2026.2`)**: Strongly Consistent Tables and online vNode-to-Tablet migration remain experimental in `2026.2`, and until `2026.3` leader-aware drivers land, non-leader requests pay an extra intra-cluster forwarding hop ([ScyllaDB Raft Strong Consistency](https://www.scylladb.com/2026/06/24/raft-strong-consistency/)).
- **Licensing Lock-In**: Moving off AGPL to source-available core releases creates legal review friction compared to Apache-2.0/MIT engines (e.g., YugabyteDB core, FoundationDB, TigerBeetle).

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - `2026.2` (June 2026) introduced experimental per-tablet Raft Strongly Consistent Tables with follower-to-leader forwarding; leader-aware drivers are targeted for `2026.3` ([ScyllaDB Raft Strong Consistency](https://www.scylladb.com/2026/06/24/raft-strong-consistency/)).
  - Tablets support parallel multi-node add/remove, per-table dynamic split/merge (`target_tablet_size_in_bytes`, ~100 tablets/shard target), and Group 0 Raft metadata coordination ([ScyllaDB Tablets FAQ](https://www.scylladb.com/2025/06/24/scylladb-tablets-answering-your-top-questions/)).
  - Core ScyllaDB releases are now source-available rather than AGPL ([SoftwareMill Sep 2026](https://softwaremill.com/scylladb-beyond-cassandra-tablets-raft/)).
- **Vendor Claims**:
  - Marketing claims of "billion-scale data" and predictable low latency for Real-Time AI depend heavily on partition-key cardinality, NVMe I/O isolation, and disabling swap/CPU throttling.

## Cross-Platform, Wasm & Android Implications

- ScyllaDB is a Linux server-side database (Seastar relies on Linux AIO/`io_uring`, pinned CPU cores, and direct NVMe access)—not an embedded mobile/Wasm engine. Browser/Android clients (`id`) talk to ScyllaDB strictly via backend gateways (e.g., Rust services using `scylla-rust-driver` or Alternator HTTP endpoints).

## Relevance to `developing-today/code`

- **Architectural Pattern**: ScyllaDB's split between **Group 0 Raft** (global topology/schema) and **per-tablet Raft** (data-plane concurrency) plus piggybacked leader hints in responses is a clean blueprint for `Fleet` and `Super` distributed state services.
- **Deployment Fit**: For our self-hosted `Fleet` / `Super` stack, source-available licensing and lack of relational SQL make YugabyteDB/CloudNativePG/FoundationDB stronger defaults unless a dedicated high-write telemetry/event workload specifically needs CQL or DynamoDB-compatible Alternator.
- **Next Action**: See starter comparison [`scylladb-tablets-and-per-tablet-raft-vs-cockroachdb-and-yugabyte-starter.md`](./scylladb-tablets-and-per-tablet-raft-vs-cockroachdb-and-yugabyte-starter.md).

## Primary Sources

- [Riding the Raft to Strong Consistency in ScyllaDB (Jun 24, 2026)](https://www.scylladb.com/2026/06/24/raft-strong-consistency/)
- [If You Think ScyllaDB Is Just Cassandra in C++, Look Again — SoftwareMill (Sep 23, 2026)](https://softwaremill.com/scylladb-beyond-cassandra-tablets-raft/)
- [ScyllaDB Tablets: Answering Your Top Questions (Jun 24, 2025)](https://www.scylladb.com/2025/06/24/scylladb-tablets-answering-your-top-questions/)
