# Fly.io Corrosion `v1.0.0` (2025–2026): Gossip-Replicated SQLite, `cr-sqlite` CRDTs, `Foca` SWIM + `Quinn` QUIC, `pgwire`, Tombstone GC, and Antithesis DST vs. `rqlite`, `etcd`, and Turso

- **Status**: Living Research Reference (Lane 4 — Databases, AuthZ & Infra)
- **Last Verified**: 2026-12-26
- **Tracking**: `Refs #20785`
- **Batch**: `research-library-lane4-b105-v1`
- **Scope**: `superfly/corrosion` (`v0.1.0` → `v1.0.0`, May 14, 2026, and late-2026 `main` crates), gossip-replicated SQLite architecture (`cr-sqlite` CRDTs, `foca` SWIM membership, `quinn` QUIC transport, `uhlc` hybrid logical clocks), PostgreSQL wire protocol v3 (`pgwire`) and HTTP streaming subscriptions, optional tombstone GC, Antithesis deterministic simulation testing, real-world production failure modes, and architectural fit vs. `rqlite`, `etcd`, Turso, and Litestream for `developing-today/code` (`fleet`, `id`, `super`, `launchpad`, and homelab clusters).

## 1. Executive Summary & 2026 Inflection Point

[Fly.io Corrosion](https://github.com/superfly/corrosion) (`Apache-2.0`, Rust) is a decentralized, gossip-replicated SQLite state distribution engine originally built to replace HashiCorp Consul for global service discovery and routing state across Fly.io's worldwide worker fleet ([Corrosion — The Fly Blog, Oct 22, 2025](https://fly.io/blog/corrosion/)). Rather than forcing every regional host to traverse a wide-area Raft consensus leader (300ms+ cross-ocean round trips), Corrosion treats each host as authoritative for its own rows, maintains a local SQLite database on every node (sub-millisecond local reads), resolves concurrent mutations via `cr-sqlite` CRDTs, and propagates batched changesets over QUIC using SWIM cluster membership ([superfly/corrosion README](https://github.com/superfly/corrosion/blob/main/README.md)).

Four 2025–2026 milestones moved Corrosion from an internal Fly.io experiment to a production-hardened distributed state primitive:

1. **`v1.0.0` Release (May 14, 2026, commit `11edb1e`)** ([superfly/corrosion releases](https://github.com/superfly/corrosion/releases)): Shipped a PostgreSQL wire protocol v3 (`pgwire`) read-only API with TLS and an `unnest` table-valued function for bulk array queries, lightweight primary-key streaming (`v1/updates/:table`), `v1/health`, parallel state synchronization with recency prioritization (`#78`, `#201`, `#373`, `#431`), reduced `bookie` lock contention and memory footprint (`#189`, `#433`), optional garbage collection for tables that do not reuse primary keys (`#418`), and expanded Antithesis deterministic simulation testing (`#463`).
2. **Breaking `v0` → `v1.0.0` Schema Transition**: `v1.0.0` changed the `<table>__crsql_clock` schema and removed `__corro_bookkeeping`. Existing `v0` clusters cannot upgrade in-place and must be re-bootstrapped (reseeded) from a single snapshot ([superfly/corrosion releases](https://github.com/superfly/corrosion/releases)).
3. **Late-2026 Crate Modernization (`Cargo.toml` `9408f65`, Dec 2026)** ([superfly/corrosion Cargo.toml](https://github.com/superfly/corrosion/blob/main/Cargo.toml)): Dropped the custom `quinn` fork in favor of upstream `quinn 0.11.12` / `quinn-proto 0.11.18` (`#589`), alongside `rusqlite 0.38.0` (bundled SQLite), `foca 0.19.0`, `uhlc 0.9`, `axum 0.8.4`, `rustls 0.23.0` (`ring`), `papaya 0.2.3`, `bincode 2.0`, `zstd 0.13`, and `antithesis_sdk 0.2.5`.
4. **Honest Production Postmortems & Two-Tier Regionalization** ([Corrosion — The Fly Blog](https://fly.io/blog/corrosion/); [Fly.io Infra Log, Dec 7, 2026](https://fly.io/infra-log/)): Fly.io publicly documented three severe Corrosion-era outages (a contagious Tokio `RwLock` deadlock, a nullable-column DDL reconciliation storm, and a Consul retry write-amplification loop) and responded by splitting global state into two tiers (regional clusters for fine-grained instance state + a thin global app-to-region map), eliminating partial updates, and adding Tokio event-loop watchdogs.

## 2. Architecture & Protocol Mechanics

Corrosion's architecture resembles a **link-state routing protocol (like OSPF) backed by SQLite** rather than a consensus database ([Corrosion — The Fly Blog](https://fly.io/blog/corrosion/)).

### 2.1 Core Crate Stack (Verified from `Cargo.toml`, Dec 2026)

| Layer                    | Crate / Component                                                     | Role & Verified Details                                                                                                    |
| :----------------------- | :-------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------- |
| **Local Storage**        | `rusqlite 0.38.0` (bundled SQLite) + `deadpool-sqlite 0.12.0`         | Local WAL-mode SQLite per node; `< 1 ms` local reads; extensions loaded (`vtab`, `array`, `series`, `serde_json`).         |
| **CRDT Engine**          | `cr-sqlite` (`crsql_as_crr`, `crsql_changes`, `<table>__crsql_clock`) | Opt-in per-table Conflict-Free Replicated Relations (CRRs); column-level causal ordering and deterministic merge.          |
| **Membership**           | `foca 0.19.0` (`bincode-codec`)                                       | SWIM protocol (random-subset probing + indirect suspect checks) for rapid cluster membership convergence.                  |
| **Transport**            | `quinn 0.11.12` + `rustls 0.23.0` (`ring`) / `quinn-plaintext 0.3.0`  | Peer-to-peer QUIC streams for gossip broadcasts and anti-entropy state reconciliation; upstreamed in `#589`.               |
| **Clocks & Bookkeeping** | `uhlc 0.9` + `rangemap 1.5.1` + `papaya 0.2.3`                        | Hybrid logical clock timestamps, version-range gap tracking, and concurrent lock-reduced bookkeeping (`#433`).             |
| **APIs & Templating**    | `axum 0.8.4`, PostgreSQL wire v3, `rhai 1.15.1`, `corro-client`       | HTTP SQL API, streaming subscriptions (`v1/updates/:table`), read-only `pgwire` with `unnest`, live Rhai config rendering. |
| **Verification**         | `antithesis_sdk 0.2.5` + `.antithesis/client/rust-load-generator`     | Multiverse deterministic simulation testing for concurrency, partition, and gap-recovery bugs (`#463`).                    |

### 2.2 How `cr-sqlite` Conflict Resolution Actually Works

Per [superfly/corrosion `doc/crdts.md`](https://github.com/superfly/corrosion/blob/main/doc/crdts.md), marking a table via `crsql_as_crr('my_machines')` attaches triggers that populate `<table>__crsql_clock` and expose changes through the `crsql_changes` virtual table (`table`, `pk`, `cid`, `val`, `col_version`, `db_version`, `site_id`, `cl`, `seq`).

Two subtle semantics are critical for engineers designing schemas on Corrosion:

1. **Deterministic Tie-Breaking Is NOT Wall-Clock LWW**: When two nodes concurrently modify the same column of the same primary key, `cr-sqlite` resolves conflicts strictly in order of:
   - Highest `col_version` (per-column Lamport counter — incremented on each local update to that column).
   - Highest `val` using SQLite's lexicographic `max()` (e.g., `'started'` beats `'destroyed'` when both have `col_version = 2`!).
   - `site_id` (random 16-byte actor ID generated per `corrosion.db` instance).
     This guarantees strong eventual convergence across all nodes, but **concurrent multi-writer updates to the same column can yield counterintuitive semantic winners** if schemas assume wall-clock recency or state-machine monotonicity. Corrosion works best when **each row or partition has a single authoritative writer** (e.g., each worker node owns its own rows).
2. **Schema & Write Constraints**:
   - Every `NOT NULL` column on a CRR table **must specify a `DEFAULT` value** to preserve forward/backward compatibility during rolling schema changes ([`doc/crdts.md`](https://github.com/superfly/corrosion/blob/main/doc/crdts.md)).
   - **All writes MUST pass through Corrosion's API** — direct writes to `corrosion.db` via external SQLite clients bypass Corrosion's batching/broadcast pipeline (or corrupt clock tables if `cr-sqlite` is not loaded). Local readers, however, can read SQLite directly or via HTTP/`pgwire`.

### 2.3 Synchronization, Subscriptions & `v1.0.0` Tombstone GC

- **Gossip + Anti-Entropy Reconciliation**: Each HTTP write transaction generates batched changesets broadcast to a random subset of SWIM peers over QUIC, backed by periodic anti-entropy sync that exchanges version ranges (`rangemap`) to heal missed packets or partition gaps. `v1.0.0` added parallel synchronization, recency-prioritized change delivery (`#373`), and burstable change processing (`#431`).
- **SQL Streaming Subscriptions**: Clients subscribe to arbitrary SQL queries over HTTP or stream lightweight primary-key notifications via `v1/updates/:table` (`#262`), enabling edge proxies or local agents to react to fleet changes in seconds without polling.
- **Optional Tombstone Garbage Collection (`#418`)**: CRDTs retain deletion metadata (tombstones in clock tables) so resurrected partitions do not revive deleted rows. `v1.0.0` introduced optional garbage collection specifically for tables that **never reuse primary keys** (e.g., UUIDv4/UUIDv7 or ULID-keyed ephemeral workloads), preventing unbounded clock-table bloat on high-churn fleets.

## 3. Production Failure Modes & Operational Trade-Offs

Fly.io's [October 2025 Corrosion postmortem essay](https://fly.io/blog/corrosion/) and [December 2026 Infra Log](https://fly.io/infra-log/) provide rare, high-signal evidence of where gossip-CRDT state distribution fails in practice:

1. **Blast-Radius Amplification of Client Bugs (Sep 1, 2024 Global Outage)**: Because Corrosion propagates a newly written record to every edge proxy in seconds, a latent Rust `if let` `RwLock` drop-order bug in the proxy's update handler deadlocked every proxy fleet-wide almost simultaneously. **Mitigation**: Mandatory Tokio event-loop watchdogs that crash-restart stalled processes, plus **two-tier regionalization** (regional Corrosion clusters hold fine-grained workload state; a small global cluster holds only coarse app-to-region mappings).
2. **Nullable-Column DDL Gossip Storms**: Adding a nullable column to a large CRR table forced `cr-sqlite` to populate clock entries for every existing row, causing thousands of nodes to flood reconciliation traffic simultaneously as if every workload on Earth had mutated at once. **Mitigation**: Treat CRR DDL changes as high-blast-radius operations; test migrations under realistic row counts before rollout.
3. **Retry-Loop Write Amplification**: When an external dependency (Consul mTLS) expired, worker backoff loops repeatedly invoked the state-update path, generating continuous Corrosion writes that saturated fleet uplinks. **Mitigation**: Idempotent full-entity re-publishing (replacing fragile partial updates) where Corrosion filters no-op diffs locally before gossiping.
4. **No Linearizability or Global Uniqueness**: Corrosion cannot enforce cross-node `UNIQUE` constraints, distributed locks, leader leases, or strict serializability. Using it for billing ledgers, secret rotation, or Raft-style leader election is an anti-pattern. Fly.io explicitly kept Macaroon tokens (`tkdb`) and secrets (`Pet Sematary`) on simpler **SQLite + Litestream** rather than Corrosion ([Corrosion — The Fly Blog](https://fly.io/blog/corrosion/)).
5. **Non-In-Place Major Upgrades (`v0` → `v1.0.0`)**: Changing internal CRDT clock schemas requires reseeding the cluster from a clean snapshot rather than rolling upgrades. Operators must maintain automated object-storage checkpoints and rehearse full cluster reboots.

## 4. Benchmarks, Performance & Verification Posture

- **Verified Operational Claims (Fly.io Production Experience — No Public Synthetic Suite)**:
  - **Local Read Latency**: `< 1 ms` from the host-local SQLite file vs. `300 ms+` for cross-continent round trips to a centralized consensus cluster ([README.md](https://github.com/superfly/corrosion/blob/main/README.md)).
  - **Convergence**: Seconds across thousands of globally distributed worker nodes over a WireGuard mesh ([Corrosion — The Fly Blog](https://fly.io/blog/corrosion/)).
  - **Deterministic Simulation Testing**: Fly.io adopted **Antithesis** (`antithesis_sdk 0.2.5`, `.antithesis/client/rust-load-generator`), which reproduced a subtle `parking_lot` concurrency bug and continuously exercises Corrosion's sync/gap-recovery state machine (`#463`).
- **Evidence Gap**: Corrosion does not publish standardized YCSB/Jepsen throughput or tail-latency curves across cluster sizes (e.g., 10 vs. 100 vs. 1,000 nodes) or measure SQLite WAL checkpoint stalls under heavy `cr-sqlite` trigger overhead. Any adoption in `developing-today/code` requires a local multi-node benchmark measuring convergence latency, CPU overhead, and WAL size under realistic churn.

## 5. Cross-Platform, Wasm & Android Implications

- **Linux & macOS Native Binaries**: `v1.0.0` publishes signed prebuilt tarballs for `x86_64-unknown-linux-gnu` (75.7 MB), `aarch64-unknown-linux-gnu` (64.2 MB), and `aarch64-apple-darwin` (17.1 MB) ([releases](https://github.com/superfly/corrosion/releases)).
- **Android / Edge Devices**: Corrosion is a server/host daemon (QUIC + SWIM + local SQLite + Tokio) intended for always-on nodes on a mesh (e.g., WireGuard / Tailscale / Cloudflare VPC), **not** battery-constrained mobile devices that sleep frequently (SWIM churn from sleeping phones would trigger constant suspect/dead/rejoin storms). For Android/Wasm client-side offline-first sync, prefer [Evolu / Triplit](./evolu-vs-triplit-post-quantum-symmetric-e2ee-relays-range-reconciliation-and-local-first-sqlite-2026.md) or [Turso Sync](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md).
- **Wasm Compatibility**: Not applicable to the Corrosion server binary (relies on native `rusqlite`, `cr-sqlite` C/Rust extension, `quinn` UDP sockets, and Tokio), though Wasm/browser/Roc clients can consume Corrosion's HTTP JSON API or `v1/updates/:table` SSE/streaming endpoints.

## 6. Comparative Positioning: Corrosion vs. `rqlite`, `etcd`, Turso & Litestream

| Dimension                               | **Fly.io Corrosion `v1.0.0`**                                       | **`rqlite` `v10.10.2`**                                        | **`etcd` `v3.7.x`**              | **Turso (`0.8.4` / Cloud)**              | **SQLite + Litestream `0.5`**                |
| :-------------------------------------- | :------------------------------------------------------------------ | :------------------------------------------------------------- | :------------------------------- | :--------------------------------------- | :------------------------------------------- |
| **Replication Model**                   | SWIM gossip + QUIC + `cr-sqlite` CRDTs                              | Raft consensus over SQLite                                     | Raft consensus over `bbolt` KV   | Embedded MVCC + async remote sync        | Single-writer WAL streaming to S3/R2         |
| **Consistency**                         | Strong eventual (per-column CRDT)                                   | Linearizable / stale reads                                     | Linearizable + MVCC watches      | Local ACID + eventual sync               | Single-writer ACID + async replicas          |
| **Multi-Region / WAN Writes**           | Local writes, zero WAN lock                                         | Leader round trip required                                     | Degrades sharply over WAN        | Local writes / edge replicas             | Single primary only                          |
| **Cluster Scale**                       | Hundreds to thousands of nodes                                      | 3–7 voting nodes (small quorum)                                | 3–7 voting nodes                 | Embedded per-device / server             | 1 primary + N read replicas                  |
| **Query & Watch Surface**               | Full SQLite SQL, `pgwire` v3, HTTP SQL & PK streams                 | SQLite SQL over HTTP + CDC                                     | Prefix KV + Watch streams        | SQLite-compatible SQL                    | Local SQLite SQL                             |
| **Best Fit in `developing-today/code`** | `fleet` node/service routing & presence maps across homelab + cloud | Small strongly-consistent control state (leases, locks, flags) | Kubernetes / Talos control plane | `id` local-first embedded DB + edge sync | Low-churn secrets/tokens/single-writer state |

## 7. Concrete Relevance & Recommendations for `developing-today/code`

1. **`fleet` & Multi-Site Homelab Service Discovery (High Fit — Conditional on Single-Writer Row Ownership)**:
   - For `fleet` nodes spanning the Threadripper homelab, cloud VMs, and edge workers over WireGuard/Tailscale, Corrosion provides `< 1 ms` local SQL queries over fleet inventory, health, and routing tables without a fragile cross-WAN Raft quorum.
   - **Rule of Thumb**: Enforce strict **single-writer ownership per row** (each node writes only its own `node_id`-keyed rows), use UUIDv7/ULID primary keys so `v1.0.0` tombstone GC (`#418`) can safely run, and keep strong-consistency leases/locks in [`rqlite`](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md) or [`etcd`](./etcd-v36-to-v375-2025-2026-rangestream-v3store-bootstrap-bbolt-151-dec-2026-security-fixes-and-talos-k8s-137-hardening-2026.md).
2. **`id` & `super` (Clear Architectural Boundary)**:
   - Do **not** use Corrosion for `id` user-facing offline-first documents (where mobile sleep/wake churn breaks SWIM) or `super` transactional/AuthZ invariants (where CRDT lexicographic tie-breaking would violate invariants). Keep `id` on local-first sync/CRDTs (Iroh/Willow/Turso) and `super` on linearizable stores.
3. **Rust & Operations Patterns Worth Borrowing Immediately**:
   - Adopt Fly.io's **Tokio event-loop watchdog** pattern in `fleet` and `id` async daemons to turn silent lock/deadlock bugs into bounded self-healing restarts.
   - Prefer **full-entity idempotent state publication** over incremental partial patches in distributed control-plane sync loops.
   - Evaluate `corro-client` (`#126`) and the read-only `pgwire` v3 endpoint for Rust/SQL observability tooling if a `fleet` prototype is built.

## 8. Cross-Links & Related Catalog Entries

- [`rqlite` (`v9.0`–`v10.10.2`, 2025–2026): Raft-Replicated SQLite, CDC & Non-Blocking Snapshots](./rqlite-v9-to-v10-10-2-2025-2026-raft-replicated-sqlite-cdc-non-blocking-snapshots-deterministic-seeding-and-security-hardening-2026.md)
- [`rqlite` `v10.10.2` CDC & Raft SQLite vs. Turso MVCC and `etcd` for Fleet & Homelab Control State](./rqlite-v10-10-2-cdc-and-raft-sqlite-vs-turso-mvcc-and-etcd-for-fleet-and-homelab-control-state-2026.md)
- [Turso `0.8.4` & Turso Cloud: MVCC `BEGIN CONCURRENT`, Native Encryption & BYOK (2026)](./turso-084-and-turso-cloud-mvcc-begin-concurrent-native-encryption-and-byok-2026.md)
- [`etcd` `v3.6`–`v3.7.5` (2025–2026): RangeStream, `bbolt` 1.5.1 & Talos Hardening](./etcd-v36-to-v375-2025-2026-rangestream-v3store-bootstrap-bbolt-151-dec-2026-security-fixes-and-talos-k8s-137-hardening-2026.md)
- [Litestream `0.5`: LTX, VFS Read Replicas & SQLite Replication (2026)](./litestream-05-ltx-vfs-read-replicas-and-supabase-turso-acquisition-vs-cloudflare-d1-for-id-launchpad-and-fleet-2026.md)
- [Evolu vs. Triplit: Post-Quantum E2EE Relays & Local-First SQLite (2026)](./evolu-vs-triplit-post-quantum-symmetric-e2ee-relays-range-reconciliation-and-local-first-sqlite-2026.md)
- [FoundationDB `7.3`–`8.0` (2025–2026): Deterministic Simulation & Redwood Storage](./foundationdb-73-to-80-2025-2026-deterministic-simulation-ptree-mvcc-sharded-rocksdb-redwood-backup-v2-and-version-vectors-2026.md)

## 9. Primary Sources & Citations

- [superfly/corrosion GitHub Repository (`Apache-2.0`)](https://github.com/superfly/corrosion)
- [superfly/corrosion Releases (`v1.0.0`, May 14, 2026)](https://github.com/superfly/corrosion/releases)
- [superfly/corrosion `Cargo.toml` (Dec 2026, commit `9408f65`)](https://github.com/superfly/corrosion/blob/main/Cargo.toml)
- [superfly/corrosion `README.md`](https://github.com/superfly/corrosion/blob/main/README.md)
- [superfly/corrosion `doc/crdts.md` (`cr-sqlite` Mechanics & Tie-Breaking)](https://github.com/superfly/corrosion/blob/main/doc/crdts.md)
- [Corrosion — The Fly Blog (Thomas Ptacek & Peter Cai, Oct 22, 2025)](https://fly.io/blog/corrosion/)
- [Fly.io Infra Log (Dec 7, 2026)](https://fly.io/infra-log/)
