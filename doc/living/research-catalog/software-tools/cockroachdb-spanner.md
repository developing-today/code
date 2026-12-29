# Multi-Shard Distributed SQL: Google Cloud Spanner & CockroachDB

- **Status:** `Deep Research Complete`
- **Category:** `software-tool`
- **Lane:** `lane-4` (`databases-authz-infra`)
- **Tracking Issue(s):** `#20785`, `#18437`, `#27667`, `#28168`
- **Related Entries:** [`zanzibar-authzed-spicedb.md`](zanzibar-authzed-spicedb.md), [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md), [`turso-libsql.md`](turso-libsql.md), [`cloudflare-workerd.md`](cloudflare-workerd.md), [`cozystack-talos-kubernetes.md`](cozystack-talos-kubernetes.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

**Multi-shard distributed SQL ("NewSQL") databases** combine horizontal range-based sharding and automatic consensus replication with full ACID multi-key transactions and relational SQL semantics. **Google Cloud Spanner** (originally published at OSDI 2012; commercially managed on Google Cloud) pioneered globally distributed **externally consistent** transactions using synchronized atomic/GPS clocks (**TrueTime**). **CockroachDB** (Cockroach Labs; current supported versions **v26.2** GA and **v25.4** LTS as of late 2026) adapted Spanner's range-sharded consensus architecture to commodity cloud and bare-metal hardware using **Hybrid Logical Clocks (HLCs)** and the **PostgreSQL wire protocol**.

## 2. Architecture, Mechanics & Specification

### 2.1 Sharding, Consensus & Storage

- **Automatic Range Sharding**: Both systems map SQL tables onto a sorted key-value space partitioned into contiguous ranges/splits (e.g., CockroachDB defaults to 512 MiB ranges; Spanner splits dynamically by size and load).
- **Per-Range Consensus**:
  - **Spanner**: Multi-Paxos groups per split, layered on Google's Colossus distributed filesystem.
  - **CockroachDB**: Multi-Raft groups per range backed by Pebble (an LSM-tree storage engine written in Go), with automatic rebalancing, leaseholder routing, and WAL failover to secondary disks during storage stalls.
- **Distributed Atomic Commit**:
  - **Spanner**: Two-Phase Commit (2PC) over Paxos groups, with **commit-wait** enforcing external consistency.
  - **CockroachDB**: Uses **Parallel Commits** (pipelining transaction-record staging with intent writes so single-region multi-range commits often complete in 1 consensus RTT rather than 2).

### 2.2 Time, Clocks & Isolation Guarantees

| Property                       | Google Cloud Spanner                                                                                                                           | CockroachDB (`v25.4` LTS / `v26.2` GA)                                                                                                                                                                                                                                                          |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Clock primitive**            | **TrueTime** (GPS + atomic clocks per datacenter; bounded uncertainty `TTinterval {earliest, latest}`)                                         | **Hybrid Logical Clocks (HLC)** over NTP/PTP with configured max clock offset                                                                                                                                                                                                                   |
| **Consistency / Isolation**    | **External consistency** (strict serializability — linearizable real-time transaction order)                                                   | **Serializable** (SSI-like via MVCC + HLC; cannot guarantee strict real-time ordering across uncoordinated clients if clocks skew within max offset)                                                                                                                                            |
| **Commit latency cost**        | Every read-write commit waits out TrueTime uncertainty ($\varepsilon$, typically low single-digit ms)                                          | No TrueTime commit-wait, but read-restart loops occur when encountering timestamps within the uncertainty window                                                                                                                                                                                |
| **SQL Dialects & Multi-Model** | GoogleSQL + **PostgreSQL interface**; **Spanner Graph** (Cypher/GQL over ACID tables, zero ETL) + native Vector Search (`K_NEAREST_NEIGHBORS`) | **PostgreSQL wire protocol** (broad driver/ORM compatibility; v26.2 enables hybrid post-quantum TLS 1.3 key exchange by default)                                                                                                                                                                |
| **Deployment & Licensing**     | Proprietary fully managed GCP service (`99.999%` multi-region SLA)                                                                             | Self-hosted or managed (**Cockroach Continuum** launched Sep 2026); **CockroachDB Software License** (proprietary; requires paid Enterprise or Enterprise Free license key for multi-node clusters beyond 7-day grace; single-node dev free; no external DBaaS hosting; gov excluded from Free) |

### 2.3 Cross-Platform, Edge/Wasm & Local-First Implications

- Neither Spanner nor CockroachDB is an embedded/local-first engine (unlike SQLite/libSQL/Turso). Edge workers (Cloudflare Workers) and mobile clients talk to them over HTTP/gRPC or PostgreSQL TCP proxies (e.g., Cloudflare Hyperdrive / connection poolers).
- For read-heavy global edge workloads, both support **bounded-staleness / follower reads** (reading from a nearby replica at a safe past timestamp without a cross-region consensus round-trip), trading strict freshness for single-digit ms local reads.

## 3. State of the Art, Trade-Offs & Failure Modes

### Comparable Systems

- **YugabyteDB**: Spanner-inspired distributed SQL using Raft + RocksDB (DocDB) and reusing the actual PostgreSQL C query layer (higher PostgreSQL feature parity than CockroachDB, Apache-2.0 core).
- **TiDB**: MySQL-compatible distributed SQL (TiKV Raft KV + TiFlash columnar HTAP).
- **Turso / libSQL & Cloudflare D1/DO**: Single-writer SQLite-per-tenant/shard model — orders of magnitude simpler and cheaper for tenant-isolated or edge-local workloads, but lacks automatic multi-shard ACID transactions.

### Key Trade-Offs & Verified Failure Modes

1. **Cross-Region Write Amplification & RTT Floor**: Synchronous Raft/Paxos quorum writes across 3 continents incur the speed-of-light RTT to the nearest quorum peer (typically 40–100+ ms) regardless of CPU speed. Multi-region designs must use regional-by-row homing or non-voting read replicas to keep hot writes fast.
2. **Clock-Skew Hazards in HLC Clusters (CockroachDB)**: If NTP/chrony drifts beyond `--max-offset` (default 500 ms), CockroachDB intentionally halts/crashes the skewed node to preserve serializability; unmanaged homelab/VM clocks (e.g., hypervisor pause/resume) can trigger cascading node exits.
3. **Transaction Contention & Serialization Retries**: Under `SERIALIZABLE` isolation, hot rows (e.g., global counters, leaderboard heads, monotonically increasing PKs) cause write-intent contention and `40001` (`serialization_failure`) retries; schemas must use UUIDs/hash-sharded indexes and application-level retry loops.
4. **Licensing & Lock-In Risk (Verified)**: Spanner is GCP-only; CockroachDB's transition to the proprietary CockroachDB Software License (with license-key enforcement and throttling on expiration for v24.3+) restricts commercial/SaaS self-hosting without a paid agreement.
5. **Operational Overhead for Small Clusters**: Running multi-Raft/Paxos distributed SQL for `< 100 GB` or single-tenant workloads adds memory, CPU, and quorum-management overhead compared to single-node PostgreSQL or sharded SQLite.

## 4. Related Entities for Recursive Discovery

- [`zanzibar-authzed-spicedb.md`](zanzibar-authzed-spicedb.md) — Spanner and CockroachDB as the two strongly consistent distributed datastores for SpiceDB/Zanzibar.
- [`graph-sharding-100m-to-1b.md`](../topics-concepts/graph-sharding-100m-to-1b.md) — Comparing manual SQLite sharding (`id-store` / D1) against automatic range-sharded distributed SQL.
- [`turso-libsql.md`](turso-libsql.md) — Embedded SQLite replicas vs. multi-shard Raft/Paxos SQL.
- [`cozystack-talos-kubernetes.md`](cozystack-talos-kubernetes.md) — Running stateful distributed databases (PostgreSQL, FoundationDB, ClickHouse, CockroachDB) on Kubernetes + LINSTOR/DRBD.
- **Queued for future Lane 4 research**: `foundationdb`, `yugabytedb`, `graph-databases-neo4j-kuzu-helixdb`, `decentralized-databases-orbitdb-triplit-electric`.

## 5. Primary Citations & Links

- Google Cloud Spanner Release Notes (incl. Spanner Graph & PostgreSQL interface, updated Dec 2026): https://docs.cloud.google.com/spanner/docs/release-notes
- CockroachDB Supported Releases Overview (`v26.2` GA, `v25.4` LTS, updated Dec 2026): https://docs.cockroachlabs.com/docs/releases
- CockroachDB Licensing FAQs (CockroachDB Software License, Enterprise Free, 7-day grace & expiration throttling): https://docs.cockroachlabs.com/docs/stable/licensing-faqs
- Cockroach Labs Platform Overview (`v26.2` post-quantum TLS 1.3, Cockroach Continuum Sep 2026): https://www.cockroachlabs.com/
- Clock Synchronization in Distributed Systems — TrueTime vs. Hybrid Logical Clocks (Mar 2026): https://codelit.io/blog/distributed-systems-clock-synchronization
- Multi-Model GraphRAG & Spanner Graph Cypher/Vector Architecture (Sep 2026): https://discuss.google.dev/t/architect-s-guide-to-graphrag-from-decoupled-stacks-to-multi-model-engines/398228

## Supplemental: Relevance to `developing-today/code`

- **When `id` Needs Multi-Shard SQL vs. Sharded SQLite (`#27667`, `#28168`)**: `id`'s current M2c architecture (`doc/2026-12-18T12-50-00Z_design_m2c_graph_scaling/`) scales `100M` rows across 10 Cloudflare D1/SQLite shards (`1.648 GiB/shard`) with epoch-fenced `GRAPH_SHARDS` and R2 chunked streaming. That stays dramatically cheaper and more edge-native than Spanner/CockroachDB so long as cross-shard multi-key ACID transactions are unnecessary.
- **GCP Credits & Spanner Graph Evaluation**: With GCP credits available for non-agentic infrastructure experiments, **Spanner Graph** (Cypher traversals + vector search over ACID tables) is a strong benchmark reference against `id-store`'s `100M → 1B` edge fixtures (`#28168`) and SpiceDB backing-store tests.
- **Licensing Caution for Self-Hosted Homelab/Fleet**: Because CockroachDB's proprietary Software License requires license keys and restricts external service hosting, self-hosted distributed SQL/KV on the basement Talos/Cozystack cluster (`#1817`) should favor truly open-source engines (e.g., PostgreSQL, FoundationDB — already packaged in Cozystack v1.7 — or YugabyteDB Apache-2.0) unless an Enterprise Free license explicitly fits the use case.
