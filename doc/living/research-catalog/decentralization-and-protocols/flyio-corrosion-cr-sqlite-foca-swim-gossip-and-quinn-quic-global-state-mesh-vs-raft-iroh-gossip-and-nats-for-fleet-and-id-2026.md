# Fly.io Corrosion (`superfly/corrosion`, 2025–2026): Rust SWIM/Foca Gossip, `cr-sqlite` CRDT SQLite, and `Quinn` QUIC Global State Mesh vs. Raft/Consul, `iroh-gossip`, and NATS JetStream

- **Category**: `decentralization-and-protocols` (Research Library Lane 2)
- **Status**: `completed`
- **Last Researched**: `2026-12-30`
- **Next Refresh**: `2027-03-30`
- **Issue Reference**: `Refs #20785`
- **Applies To**: `Fleet`, `id`, `Super`, `Launchpad`, homelab WireGuard meshes, local-first CRDT/SQLite sync

## 1. Executive Summary

Open-sourced by Fly.io and documented in depth across late 2025 and 2026 ([The Fly Blog, Oct 2025](https://fly.io/blog/corrosion/), [InfoQ Architecture Talk, Jan 2026](https://www.infoq.com/presentations/corrosion/), and [superfly/corrosion](https://github.com/superfly/corrosion)), **Corrosion** is a pure-Rust, eventually consistent distributed state and service-discovery agent that replicates a **local SQLite database** across thousands of globally distributed worker nodes without a centralized consensus cluster.

Rather than forcing cross-continental Raft quorums (300 ms+ round-trips between São Paulo, Virginia, and Sydney) for updates that are naturally owned by individual hosts, Corrosion combines four proven primitives:

1. **Local SQLite + `cr-sqlite` CRDT extension**: Every node reads and writes a local SQLite database (`< 1 ms` reads) where CRDT-managed tables emit column-level mutations into `crsql_changes` with monotonic internal versions.
2. **`Foca` (SWIM membership protocol)**: Fast, decentralized gossip-based failure detection and cluster membership without a central coordinator.
3. **`Quinn` (QUIC peer-to-peer transport)**: Encrypted, multiplexed node-to-node change broadcast and periodic anti-entropy reconciliation (typically layered over a flat WireGuard mesh such as Fly.io's global mesh or [GotaTun/WireGuard](./mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md)).
4. **Live SQL subscriptions & Rhai config templating**: Consumers subscribe to SQL queries over HTTP streaming (no polling) or render live local config files via Rhai templates directly from replicated SQLite state, plus an optional PostgreSQL wire endpoint and typed Rust client (`corro-client`).

**Bottom-line fit**: Corrosion is an ideal reference architecture (and adoptable Rust binary) for **`Fleet` and homelab service discovery / edge routing tables** where each node owns its own records, local `< 1 ms` SQL reads matter, and eventual convergence in seconds beats global Raft latency. It is **not** a drop-in replacement for strongly consistent transactional control planes (use Raft/Spanner/NATS JetStream) or untrusted multi-tenant browser/mobile P2P apps (use [Evolu](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md), [iroh-gossip](./iroh-gossip-0102-to-0103-nov-2026-hyparview-plumtree-sans-io-state-machine-slow-peer-send-queues-and-irpc-removal-for-id-and-fleet-2026.md), or [Automerge](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)).

## 2. Architecture & Protocol Mechanics

### 2.1 Why Fly.io Left Global Raft/Consul

Traditional orchestrators (Kubernetes `etcd`, HashiCorp Consul) treat a centralized consensus database as the single source of truth. Fly.io's orchestration model flips this: **individual worker hosts are authoritative for the VMs/machines they run**, while a global market/bidding API places workloads. Running a single global Consul cluster—and later building SQLite read caches in front of Consul—still bottlenecked on Raft consensus over WAN links for updates that could never conflict (each host only writes its own machine state).

### 2.2 Four-Layer Sync Pipeline

1. **Write & Change Capture (`cr-sqlite`)**: Applications or local daemons (e.g., `flyd`, or `corrosion consul sync` pulling a local Consul agent) write normal SQL statements to the node's local Corrosion HTTP/PG API. `cr-sqlite` maintains a companion clock/change-tracking shadow table for each CRDT-enabled table and surfaces column-level deltas via `crsql_changes` with per-site internal versions.
2. **Membership (`Foca` SWIM)**: Each Corrosion agent runs `Foca`, a Rust implementation of the **SWIM** (Scalable Weakly-consistent Infection-style Process Group Membership) protocol, converging quickly on alive/suspect/dead peers across thousands of hosts.
3. **Locality-First Gossip Broadcast (`Quinn` QUIC)**: Batched `crsql_changes` packets are broadcast over QUIC (`quinn`)—prioritizing nearby/low-latency peers first, which then re-broadcast to additional peers—so updates fan out across the cluster in seconds.
4. **Periodic Anti-Entropy Sync & Gap Healing**: Because gossip is best-effort and packets can drop or arrive out of order, nodes periodically run anti-entropy reconciliation against a subset of peers to detect version gaps, buffer out-of-order versions, and catch up newly joined or partitioned nodes.

### 2.3 Developer & Operator Surface

- **File-based schemas**: Drop SQL schema files to define CRDT tables and apply schema updates on the fly.
- **HTTP Streaming Subscriptions**: Subscribe to arbitrary SQL `SELECT` queries over HTTP; Corrosion pushes row-level change events without polling.
- **Rhai Templates**: Automatically render local config files (e.g., proxy upstreams, DNS tables) whenever subscribed SQLite state changes.
- **Ecosystem Adoption**: Beyond Fly.io's own global proxy mesh, external projects such as `psviderski/uncloud` have adopted Corrosion as a zero-control-plane cluster state store over WireGuard.

## 3. Design Trade-offs & Failure Modes

| Dimension                        | Strength                                                               | Verified Constraint / Failure Mode                                                                                                                                                                                                                     |
| :------------------------------- | :--------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Schema Model (`cr-sqlite`)**   | Standard SQLite queries, joins, and `< 1 ms` local reads               | **Strict `cr-sqlite` constraints**: Every CRDT table **must** have a `PRIMARY KEY`, and **`UNIQUE` constraints on non-PK columns are forbidden** (cannot be enforced without coordination).                                                            |
| **Consistency Model**            | High availability during WAN partitions; zero cross-region write locks | **Eventual consistency only**: Proxies and consumers _must_ be designed to handle stale reads gracefully (e.g., retrying another healthy backend if a recently stopped machine is still in local SQLite).                                              |
| **Blast Radius of Bad Writes**   | Global convergence in seconds across thousands of nodes                | **Relentless propagation**: As Fly.io explicitly warns, inserting corrupted or bad data into Corrosion disseminates globally within seconds; deletions propagate equally fast, but there is no central gatekeeper validating cross-node invariants.    |
| **Authoritative Recovery**       | Nodes can be wiped and rejoined via anti-entropy                       | **Dual-store pattern in practice**: Fly.io's `flyd` keeps its own authoritative local DB and writes into Corrosion so node state can be resynced from the local source of truth if Corrosion state is lost or corrupted.                               |
| **Hybrid Migration Risk**        | `corrosion consul sync` bridges legacy Consul agents locally           | **Operational incident evidence**: Fly.io's [Infra Log](https://fly.io/infra-log/) recorded an internal Corrosion/Consul sync failure on Feb 26, 2026—showing that dual-system sync bridges remain a high-leverage failure boundary during migrations. |
| **Trust & Topology Assumptions** | Fast, flat O(log N) gossip without NAT traversal overhead              | **Trusted flat-mesh assumption**: Assumes a private, fully connected overlay (e.g., WireGuard) and trusted cluster nodes; not designed for Byzantine peers, end-to-end encrypted multi-tenant clients, or uncooperative NATs.                          |

_Fact vs. Inference_: Latency figures (`< 1 ms` local SQLite vs. `>= 300 ms` cross-continental central RTT), `cr-sqlite` PK/UNIQUE constraints, `Foca`/`Quinn` stack choices, locality-first broadcast, `flyd` dual-DB pattern, and the Feb 26, 2026 Corrosion/Consul sync incident are verified directly from Fly.io's engineering blog, InfoQ presentation, GitHub README, and Infra Log.

## 4. Performance, Standards & Cross-Platform Implications

- **Read/Write Latency**: Local SQLite reads complete in **< 1 ms** versus **300 ms+** for cross-region round-trips to a centralized control plane; cluster-wide gossip convergence across thousands of worker nodes completes in **seconds** (vendor-reported production experience on Fly.io's global network; no public synthetic cross-hardware benchmark suite is published in `superfly/corrosion`).
- **Underlying Protocols & Standards**:
  - **SWIM** (Das, Gupta, Motivala 2002) via Rust `foca`.
  - **QUIC (RFC 9000)** via Rust `quinn` for authenticated, multiplexed P2P gossip and anti-entropy streams.
  - **SQLite + CRDTs (`cr-sqlite`)** for column-level LWW/causal conflict resolution.
- **Cross-Platform, Wasm & Android**:
  - **Linux/macOS/ARM64 servers**: Compiles cleanly as a single Rust binary (`cargo build --release`) suitable for Nix packaging, Talos/Kubernetes sidecars, or bare-metal homelab hosts.
  - **Browser/Wasm & Mobile (`id`)**: Corrosion is a **server-to-server cluster daemon** assuming a flat WireGuard/UDP mesh, not a browser/mobile client SDK. For browser/Android local-first SQLite sync over untrusted networks with E2EE and NAT traversal, use [Evolu](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md), [PowerSync](./powersync-2025-2026-apache-20-sync-streams-ga-managed-tables-and-rust-sqlite-core-054-vs-electricsql-zero-livestore-and-evolu-for-id-and-super-2026.md), or [LiveStore](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md) paired with Iroh/QUIC.

## 5. Comparison Matrix: Corrosion vs. Adjacent State & Sync Protocols

| System                                                                                                                                                                                                                                                               | Consensus / Sync Model                                        | Local Query Surface                                         | Transport & Topology                  | Trust Boundary                 | Best Fit in `developing-today/code`                                                             |
| :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------ | :---------------------------------------------------------- | :------------------------------------ | :----------------------------- | :---------------------------------------------------------------------------------------------- |
| **Fly.io Corrosion**                                                                                                                                                                                                                                                 | `Foca` SWIM gossip + `cr-sqlite` CRDT + periodic anti-entropy | Full local SQLite + HTTP SQL subscriptions + Rhai templates | `Quinn` QUIC over flat WireGuard mesh | Trusted cluster nodes          | **`Fleet` / homelab** decentralized service discovery, edge routing maps, live config rendering |
| **HashiCorp Consul / `etcd` (Raft)**                                                                                                                                                                                                                                 | Strongly consistent Raft quorum                               | KV / DNS / HTTP API                                         | TCP/gRPC to central quorum            | Trusted cluster nodes          | Strong leader election, strict distributed locks, small-region control planes                   |
| **[NATS 2.11–2.12 JetStream](./nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md)**                                                                                           | Raft-backed streams/KV + Counter CRDT + leaf nodes            | Pub/Sub, KV, Object Store                                   | TCP/WS/Leaf-node gateways             | Multi-tenant NKey/JWT accounts | **`Fleet` / `Super`** pub/sub messaging, work queues, leased KV locks                           |
| **[`iroh-gossip` 0.10.2–0.10.3](./iroh-gossip-0102-to-0103-nov-2026-hyparview-plumtree-sans-io-state-machine-slow-peer-send-queues-and-irpc-removal-for-id-and-fleet-2026.md)**                                                                                      | HyParView + Plumtree sans-IO pub/sub                          | Application-defined payloads                                | Iroh QUIC + NAT traversal / relays    | Public P2P / untrusted NATs    | **`id` / `Fleet`** NAT-traversing P2P topic broadcast & peer discovery                          |
| **[Evolu](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md) / [PowerSync](./powersync-2025-2026-apache-20-sync-streams-ga-managed-tables-and-rust-sqlite-core-054-vs-electricsql-zero-livestore-and-evolu-for-id-and-super-2026.md)** | RBSR E2EE SQLite / Sync Streams                               | Local SQLite (Web/Mobile/Desktop)                           | HTTPS / WebSockets / Relays           | Untrusted relays, E2EE clients | **`id` / `Super`** browser, Android, and desktop local-first user data                          |

## 6. Concrete Relevance & Actionable Recommendations

1. **`Fleet` & Homelab Service Discovery**: Evaluate `superfly/corrosion` over WireGuard ([GotaTun](./mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md)) for multi-region `Fleet` node inventories, service endpoints, and health tables where each node writes only its own rows and edge proxies need `< 1 ms` local SQL reads + Rhai-rendered config files without cross-region Raft quorums.
2. **Enforce Ownership Partitioning & Dual-DB Recovery**: Mirror Fly.io's `flyd` pattern—ensure each `Fleet` node writes only rows keyed by its own `node_id` (preventing real semantic conflicts) and retains a local authoritative state store to re-seed Corrosion if state diverges or gets poisoned.
3. **Respect `cr-sqlite` Schema Invariants Upfront**: Audit any candidate Corrosion schema for explicit `PRIMARY KEY`s and zero non-PK `UNIQUE` constraints; keep transactional billing, authz grants, or cross-node uniqueness invariants in a strongly consistent store rather than Corrosion.
4. **Clear Boundary with `id` P2P**: Keep Corrosion strictly inside trusted `Fleet`/homelab WireGuard meshes; continue using `Iroh` + `iroh-gossip` / `Willow` / `Automerge` / `Evolu` for untrusted, NAT-traversing, end-to-end encrypted `id` client sync.

## 7. Primary Sources & Related Catalog Entries

### Primary Sources

- [Corrosion · The Fly Blog (Oct 22, 2025)](https://fly.io/blog/corrosion/) — Motivation, moving away from global Consul/Raft and SQLite caches of Consul, WireGuard mesh + SWIM + QUIC + `cr-sqlite` architecture.
- [superfly/corrosion on GitHub](https://github.com/superfly/corrosion) & [Releases](https://github.com/superfly/corrosion/releases) — Rust implementation (`foca`, `quinn`, `cr-sqlite`), HTTP streaming subscriptions, Rhai templates, `corro-client`, gap/buffered version handling.
- [Fast Eventual Consistency: Inside Corrosion — Somtochi Onyekwere (InfoQ, Jan 9, 2026)](https://www.infoq.com/presentations/corrosion/) — `crsql_changes` internals, locality-first broadcast, `flyd` dual-DB pattern, PK/UNIQUE `cr-sqlite` constraints, stale-read design, and bad-data propagation caveats.
- [Fly.io Infra Log (Dec 7, 2026)](https://fly.io/infra-log/) — Production operational record including the Feb 26, 2026 Corrosion/Consul sync failure.

### Related Catalog Entries

- [Iroh Gossip 0.10.2–0.10.3: HyParView, Plumtree, Sans-IO State Machine & Slow-Peer Queues](./iroh-gossip-0102-to-0103-nov-2026-hyparview-plumtree-sans-io-state-machine-slow-peer-send-queues-and-irpc-removal-for-id-and-fleet-2026.md)
- [NATS 2.11 & 2.12: JetStream Per-Message TTL, Atomic Batch Publish, Counter CRDT & Isolated Leaf Nodes](./nats-211-and-212-2025-2026-jetstream-per-message-ttl-atomic-batch-publish-counter-crdt-delayed-schedules-and-isolated-leaf-nodes-2026.md)
- [Mullvad GotaTun & Rosenpass: Rust Userspace WireGuard & PQ PSK Rotation](./mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md)
- [Evolu Local-First E2EE SQLite, RBSR Multi-Relay & Symmetric PQC Sync](./evolu-local-first-e2ee-sqlite-rbsr-multi-relay-and-symmetric-pqc-sync-2026.md)
- [PowerSync 2025–2026: Apache-2.0 Sync Streams GA & Rust SQLite Core](./powersync-2025-2026-apache-20-sync-streams-ga-managed-tables-and-rust-sqlite-core-054-vs-electricsql-zero-livestore-and-evolu-for-id-and-super-2026.md)
- [LiveStore Event-Sourced SQLite Local-First & Cloudflare Sync](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md)
- [Automerge 3.5 vs. Loro 1.20 vs. Yjs 13.6 CRDT Comparison](./automerge-3-5-vs-loro-1-20-vs-yjs-13-6-crdt-comparison-2026-100x-memory-reduction-fugue-non-interleaving-and-wasm-bundle-tradeoffs-2026.md)
