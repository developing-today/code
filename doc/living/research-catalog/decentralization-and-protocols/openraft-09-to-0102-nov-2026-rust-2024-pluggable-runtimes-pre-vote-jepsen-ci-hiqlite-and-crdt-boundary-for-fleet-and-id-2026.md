# OpenRaft 0.9.26 to 0.10.2 (November 2026): Rust 2024, Pluggable Runtimes, Pre-Vote, Jepsen CI, Hiqlite, and the Consensus-vs-CRDT Boundary for `fleet` and `id`

- **Status**: Living Research Reference (Verified December 28, 2026)
- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`research-library-lane2-b149-v1`)
- **Tracking Issue**: `Refs #20785`
- **Applies To**: `fleet` control-plane metadata, `super` coordination/leases, `id` strong-consistency vs. CRDT boundary, and 3-node Talos/homelab Rust services

## 1. Executive Summary

While `developing-today/code` relies on CRDTs (`Automerge`, `Loro`) and content-addressed P2P sync (`Iroh`, `Willow`) for offline-first user documents, control-plane metadata, lease registries, and small replicated SQLite clusters still require **linearizable Raft consensus**. In November 2026, **`OpenRaft`** (`MIT OR Apache-2.0`) reached its **`0.10.0` → `0.10.2`** stable line (November 10–30, 2026), establishing itself as the most feature-complete async Rust Raft library ([openraft 0.10.2 - Docs.rs](https://docs.rs/crate/openraft/latest); [OpenRaft Releases - GitHub](https://github.com/databendlabs/openraft/releases); [OpenRaft - Lib.rs](https://lib.rs/crates/openraft)):

1. **`0.10.0–0.10.2` Modernization**: Moves to **Rust 2024 edition** (MSRV **Rust `1.88+`**), splits optional runtime/quorum components into dedicated crates (`openraft-rt`, `openraft-rt-tokio`, `quorum-set ^0.6.0`), adds **Pre-Vote**, **native leadership transfer**, **pipelined replication**, **configurable quorum rules**, **streamed state-machine application**, and **faster linearizable reads** via split `noop_log_id` / `committed` tracking.
2. **Runtime Agnosticism (`Tokio`, `compio`, `monoio`)**: Unlike Tokio-locked consensus crates, `openraft-rt` supports Tokio (default) as well as thread-per-core `io_uring`-oriented runtimes (`compio`, `monoio`) and single-threaded applications ([openraft-rt - crates.io](https://crates.io/crates/openraft-rt/0.10.0-alpha.31)).
3. **CI Chaos & Formal Verification Rigor**: Every push to `main` runs a deterministic **Turmoil** simulation fuzzer plus a **Jepsen suite across 8 nemesis scenarios**, with `92%` unit-test coverage and recent refinement-based formal verification alongside `raft-rs` and `TiKV` ([Verifying Real-World Distributed Systems in Rust through Refinement](https://arxiv.org/html/2612.17672v1)).
4. **Hard `0.9` → `0.10` Upgrade Boundary**: Mixed `0.9` and `0.10` nodes **cannot** participate in the same Raft group; production upgrades (such as KalamDB `0.9` moving to OpenRaft `0.10.1`) require a coordinated full-cluster shutdown/restart or export/import into a fresh data directory ([KalamDB 0.9 Release](https://kalamdb.org/blog/kalamdb-0-9-release)).

## 2. Architecture & `0.9.26` → `0.10.2` Changes

`OpenRaft` decouples consensus logic from storage (`RaftLogStorage` + `RaftStateMachine`), networking (`RaftNetworkV2` / pluggable RPC), snapshot transport, and async runtime (`openraft-rt`).

### Key `0.10` Feature Additions & Breaking API Surface

| Area                      | `0.9.26` (Bug-Fix Branch)    | `0.10.0 → 0.10.2` (Nov 10–30, 2026)                                                                              | Operational / Code Impact                                                                                           |
| :------------------------ | :--------------------------- | :--------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------ |
| **Toolchain**             | Rust 2021                    | **Rust 2024 edition**, MSRV **`1.88+`**                                                                          | Aligns with modern Rust workspaces; verify Nix toolchain pin `>= 1.88`.                                             |
| **Runtimes**              | Tokio-centric                | **`openraft-rt`**: Tokio, **`compio`**, **`monoio`**, single-threaded                                            | Enables thread-per-core / `io_uring` storage nodes without rewriting consensus.                                     |
| **Safety & Availability** | Standard election            | **Pre-Vote**, **native leadership transfer**, **configurable quorum rules** (`quorum-set ^0.6.0`)                | Prevents partitioned-node term inflation; supports graceful rolling restarts and custom multi-zone quorums.         |
| **Linearizable Reads**    | Single `read_log_id`         | **`Linearizer::new(node_id, noop_log_id, committed, applied)`**; owned `ReadLogId`                               | Faster linearizable follower/leader reads; requires passing both `noop_log_id` and `committed` across RPC payloads. |
| **Write Ergonomics**      | `client_write_many(entries)` | `client_write_many(entries, WriteOption::default())`; unboxed future generic `WriteRequest<'_, C, F>`            | Allows expected-leader assertions and reduces heap boxing overhead on hot write paths.                              |
| **Forward Compat**        | Exhaustive label enums       | `#[non_exhaustive]` on `ErrorVerb`, `RPCTypes`, `Operation`, `CommandName`, etc.; `PeekableReceiver::try_peek()` | Prevents future minor-release match breakage; async `peek()` vs. nonblocking `try_peek()`.                          |

### Wire & On-Disk Upgrade Caveat (`data-change` Policy)

OpenRaft remains pre-`1.0` and tags commits with `data-change:` whenever on-disk serialization changes. As confirmed by KalamDB `0.9` (November 30, 2026), **mixed `0.9` and `0.10` clusters are unsupported**—upgrading requires either a coordinated cluster stop/upgrade or a clean export/import into a fresh data directory ([KalamDB 0.9 Release](https://kalamdb.org/blog/kalamdb-0-9-release)).

## 3. Verification, Chaos Testing & Benchmarks

- **Deterministic Simulation & Jepsen CI (Verified)**: OpenRaft maintains `92%` unit-test coverage, runs a deterministic **Turmoil** simulation fuzzer on every CI build, and executes a **Jepsen suite with 8 nemesis scenarios on every push to `main`**: network partition, process pause, process kill, slow packets, flaky packets, clock skew, membership churn, and all seven combined ([databendlabs/openraft - GitHub](https://github.com/databendlabs/openraft)).
- **Refinement Verification (December 2026)**: A December 10, 2026 paper (_"Verifying Real-World Distributed Systems in Rust through Refinement"_) formally verified `OpenRaft`, `raft-rs`, `TiKV`, and `smoltcp` without regressing runtime performance ([arXiv:2612.17672v1](https://arxiv.org/html/2612.17672v1)).
- **Throughput Benchmarks (Vendor-Reported)**: With minimal in-memory storage and networking, OpenRaft reports **`33,000 writes/sec`** for a single writer and **`5,615,000 writes/sec`** with batch writes ([openraft 0.10.2 - Docs.rs](https://docs.rs/crate/openraft/latest)). _Caveat_: Real production throughput is bounded by disk `fsync` latency (WAL durability) and network RTT, not the in-memory consensus loop.

## 4. Production Ecosystem & Comparison (`OpenRaft` vs. `raft-rs`, `NATS JetStream`, `CRDTs`)

Production adopters include **Databend** (cloud analytics meta-service), **Walrus** (distributed message streaming), **Hiqlite** (embeddable Raft-backed SQLite + cache using mmap-based `hiqlite-wal` to cut syscalls), **KalamDB 0.9**, and **`rmqtt-cluster-raft`** ([openraft 0.10.2 - Docs.rs](https://docs.rs/crate/openraft/latest); [hiqlite-wal - Lib.rs](https://lib.rs/crates/hiqlite-wal); [rmqtt-cluster-raft - Lib.rs](https://lib.rs/crates/rmqtt-cluster-raft)).

| System / Library                    | Consistency Model                  | License              | Primary Trade-Off                                          | Best Fit in `developing-today`                                                                                 |
| :---------------------------------- | :--------------------------------- | :------------------- | :--------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------- |
| **`OpenRaft 0.10.2`**               | Linearizable Raft (library)        | `MIT OR Apache-2.0`  | Pre-`1.0` API/on-disk churn; you own WAL/RPC glue          | Custom Rust control planes (`fleet`, `super`), lease/shard coordinators, or embedded HA state via **Hiqlite**. |
| **`raft-rs` (PingCAP)**             | Linearizable Raft (state machine)  | `Apache-2.0`         | Lower-level raw tick/ready loop; heavier boilerplate       | Multi-Raft storage engines (TiKV-style) needing manual step control.                                           |
| **`NATS JetStream`**                | Linearizable Raft (broker-managed) | `Apache-2.0`         | External daemon dependency; broker-scoped KV/streams       | Event buses, work queues, and service pub/sub where embedded consensus is unnecessary.                         |
| **`Automerge` / `Loro` / `Willow`** | Eventual / CRDT / P2P sync         | `MIT` / `Apache-2.0` | No global linearizability or atomic uniqueness constraints | Offline-first `id` documents, local-first user state, and P2P replication over Iroh.                           |

## 5. Cross-Platform, Wasm & Homelab Implications

- **Server / Edge / Homelab Native Fit**: `OpenRaft 0.10.2` (and `Hiqlite` with `hiqlite-wal`) excels on 3-node or 5-node Linux/Talos clusters where nodes have stable quorum connectivity and NVMe WAL storage.
- **Not for Browser/Wasm Clients**: Raft requires stable quorum heartbeats and durable `fsync` logs; browser/Wasm and mobile clients should remain **stateless or CRDT/sync-engine clients** talking to a Raft-backed server tier rather than joining Raft quorums directly.

## 6. Recommended Actions for `developing-today/code`

1. **Adopt `OpenRaft 0.10.2+` (Not `0.9`) for Any New Rust Consensus Component**: Start directly on `0.10.2` (Rust 2024 / MSRV `1.88`) to get Pre-Vote, leadership transfer, and `openraft-rt` without taking on a future non-rolling `0.9` → `0.10` data-directory migration.
2. **Evaluate `Hiqlite` for Embedded 3-Node HA Metadata**: For lightweight `fleet` or homelab services that only need small replicated SQLite tables + caching without operating external Postgres/etcd, benchmark `Hiqlite` (`openraft` + `hiqlite-wal`) against NATS JetStream KV.
3. **Keep Strict Consensus vs. CRDT Separation in `id`**: Use Raft (`OpenRaft` / NATS JetStream) exclusively for global invariants (unique handle registration, lease ownership, shard placement), while keeping user-authored collaborative state on Automerge/Loro + Iroh/Willow.

## 7. Related Catalog Entries

- [NATS Server 2.14 to 2.15 (Late 2026): JetStream Raft Quorum Hardening, Consumer Snapshots, and Upgrade Gates](./nats-server-214-to-215-late-2026-jetstream-raft-quorum-hardening-consumer-snapshots-and-upgrade-gates-2026.md)
- [Automerge 3.6, Repo 3.0 GA, Keyhive PADME Zeroization, Keyline, Subduction, Hyper, Iroh 1.0, and Durable Objects (Dec 2026)](./automerge-36-repo-30-ga-keyhive-padme-zeroization-keyline-subduction-hyper-iroh-10-and-durable-objects-dec-2026.md)
- [Iroh 1.0 and iroh-blobs 0.90 to 1.0 (2025–2026): iRPC Connection Pool, Provider Events, and Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
- [Cap'n Proto 1.4 and capnp-rust 0.25.6 (2025–2026): Zero-Copy OCap RPC, Promise Pipelining, and Security Limits](./capnproto-14-and-capnp-rust-0256-2025-2026-zero-copy-ocap-rpc-promise-pipelining-and-security-limits-2026.md)
- [Eclipse Zenoh 1.5 to 1.7 (2025–2026): Rust Pub/Sub, Queryables, Zero-Copy SHM, Mixed-Reliability QUIC, and Zenoh-Pico](./eclipse-zenoh-15-to-17-2025-2026-rust-pub-sub-queryables-zero-copy-shm-mixed-reliability-quic-and-zenoh-pico-2026.md)
- [PowerSync (2025–2026): Apache 2.0 Sync Streams GA, Managed Tables, and Rust SQLite Core 0.5.4 vs. ElectricSQL, Zero, LiveStore, and Evolu](./powersync-2025-2026-apache-20-sync-streams-ga-managed-tables-and-rust-sqlite-core-054-vs-electricsql-zero-livestore-and-evolu-for-id-and-super-2026.md)
- [Zero 1.0 and ElectricSQL 1.6.4 (2026): Postgres Sync, Databricks Cloud Shutdown, and CRDT Boundary](./zero-10-and-electricsql-164-2026-postgres-sync-databricks-cloud-shutdown-and-crdt-boundary-for-id-and-super-2026.md)

## 8. Primary Sources

- [openraft 0.10.2 — Docs.rs](https://docs.rs/crate/openraft/latest) (November 30, 2026)
- [databendlabs/openraft Releases & 0.10 Upgrade Guide](https://github.com/databendlabs/openraft/releases)
- [databendlabs/openraft — GitHub](https://github.com/databendlabs/openraft)
- [OpenRaft — Lib.rs (`MIT OR Apache-2.0`)](https://lib.rs/crates/openraft)
- [openraft-rt — crates.io](https://crates.io/crates/openraft-rt/0.10.0-alpha.31)
- [KalamDB 0.9 Release — OpenRaft 0.10.1 Migration Notes](https://kalamdb.org/blog/kalamdb-0-9-release) (November 30, 2026)
- [hiqlite-wal — Lib.rs](https://lib.rs/crates/hiqlite-wal) (November 30, 2026)
- [Verifying Real-World Distributed Systems in Rust through Refinement](https://arxiv.org/html/2612.17672v1) (December 10, 2026)
