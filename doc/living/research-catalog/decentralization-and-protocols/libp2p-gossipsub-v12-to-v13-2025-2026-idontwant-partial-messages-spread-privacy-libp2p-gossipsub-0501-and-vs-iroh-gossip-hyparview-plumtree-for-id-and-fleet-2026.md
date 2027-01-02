# libp2p GossipSub v1.2–v1.3 (2025–2026): `IDONTWANT`, Partial Messages, SPREAD Privacy, `libp2p-gossipsub 0.50.1`, and Architectural Tradeoffs vs. `iroh-gossip` (HyParView + Plumtree) for `id` and `fleet`

- **Catalog lane:** Research Library Lane 2 — Decentralization & Protocols (`Refs #20785`)
- **Batch:** `research-library-lane2-b258-v1` (January 2, 2027)
- **Scope:** Protocol evolution of libp2p GossipSub (`v1.0` -> `v1.1` -> `v1.2` `/meshsub/1.2.0` -> `v1.3`), late-2026 specification hardening, **SPREAD** publisher-privacy extension, **`libp2p-gossipsub 0.50.1`** (Rust 2024), cross-implementation interoperability (`go-libp2p-pubsub`, `py-libp2p 0.8.3`, Nim), ProbeLab Ethereum telemetry, and direct comparison with **`iroh-gossip`** (HyParView + Plumtree) for `id` and `fleet`.

## 1. Executive Summary

GossipSub is libp2p's flagship topic-based pub/sub router, underpinning 30+ blockchain networks (including Ethereum consensus, IPFS, Filecoin, and Optimism) and expanding in 2026 into enterprise agentic AI overlays ([libp2p 2026 Annual Report](https://libp2p.io/reports/annual-reports/2026)). While `v1.0` established the hybrid eager-mesh (`D` full-message peers) plus lazy-gossip (`IHAVE`/`IWANT`) design and `v1.1` added Byzantine peer scoring (`P1`–`P7`), Flood Publishing, and Opportunistic Grafting, real-world large-payload workloads—especially Ethereum's `131 KB` blob sidecars—exposed severe duplicate-amplification bandwidth waste.

Between 2025 and late 2026, GossipSub underwent two major protocol upgrades and a privacy extension:

1. **GossipSub `v1.2` (`/meshsub/1.2.0`)**: Introduces **`IDONTWANT`** control messages so peers receiving a large message immediately tell mesh neighbors not to forward duplicate copies, cutting redundant transmission on high-fanout topics ([GossipSub Specifications](https://github.com/libp2p/specs/blob/master/pubsub/gossipsub/README.md)).
2. **GossipSub `v1.3`**: Adds **Partial Messages** (fetching only missing chunks/parts of large payloads rather than whole blobs), formal **Extensions** negotiation, protocol-violation downscoring, and **per-topic streams** to prevent head-of-line blocking across topics, led by Sigma Prime, the Ethereum Foundation, and Logos ([GossipSub v1.3 Spec](https://github.com/libp2p/specs/blob/master/pubsub/gossipsub/gossipsub-v1.3.md); [libp2p 2026 Annual Report](https://libp2p.io/reports/annual-reports/2026)).
3. **SPREAD (Privacy Extension)**: An opt-in GossipSub extension developed by SSV DAO, the University of Lisbon, and Logos that obscures which peer originally published a message without degrading propagation latency ([libp2p 2026 Annual Report](https://libp2p.io/reports/annual-reports/2026)).

For `developing-today/code`, **`iroh-gossip` (HyParView + Plumtree)** remains the primary default for `id` and `fleet` due to its QUIC-native, sans-I/O state machine, zero separate discovery-stack boilerplate, and lightweight small-to-medium topic meshes. However, **GossipSub `v1.2`/`v1.3`** is the superior blueprint (and interop target) whenever an overlay must withstand **open-internet Byzantine peers**, enforce **quantitative peer scoring**, or broadcast **large (>64 KB) payloads** where `IDONTWANT` and Partial Messages prevent mesh-wide bandwidth collapse.

## 2. Ecosystem Momentum & 2026 Signals

The [libp2p 2026 Annual Report](https://libp2p.io/reports/annual-reports/2026) highlights that libp2p's pub/sub and transport stack broadened well beyond cryptocurrency consensus in 2026:

- **Enterprise & Agentic AI adoption**: `1.7M` downloads of AGNTCY code (used by ServiceNow, Swisscom, and SoftServe) built atop libp2p networking primitives.
- **Academic velocity**: `142` research papers referenced libp2p in 2026, up `+158%` from `55` in 2024.
- **Implementation diversity & security**: `9` new libp2p implementations launched since 2025 (including Haskell `hs-libp2p` and Zig efforts), and `90` security issues were coordinated and resolved across `13` implementations—including cross-client GossipSub hardening (control-message limits and peer-scoring fixes across Go, Rust, and Nim by Sigma Prime and the Ethereum Foundation).
- **Browser reach**: **WebRTC Direct v2** shipped across Go, JS, and Python (tested on Kubo, Helia, and py-IPFS lite), letting browsers connect directly to libp2p nodes without a relay or certificate authority.

## 3. Protocol Evolution: `v1.0` -> `v1.1` -> `v1.2` -> `v1.3`

| Version  | Protocol ID / Mechanism | Core Addition                                                                          | Primary Problem Solved                                             |
| :------- | :---------------------- | :------------------------------------------------------------------------------------- | :----------------------------------------------------------------- |
| **v1.0** | `/meshsub/1.0.0`        | Mesh (`D`, `D_lo`, `D_hi`) + `IHAVE`/`IWANT` gossip                                    | Bounded amplification vs. pure floodsub                            |
| **v1.1** | `/meshsub/1.1.0`        | Peer scoring (`P1`–`P7`), Flood Publishing, Opportunistic Grafting, Prune Backoff + PX | Sybil, eclipse, and publish-withholding attacks                    |
| **v1.2** | `/meshsub/1.2.0`        | **`IDONTWANT`** control message                                                        | Duplicate bandwidth waste on large (>100 KB) payloads              |
| **v1.3** | `gossipsub-v1.3`        | **Partial Messages**, **Extensions**, **per-topic streams**, violation downscoring     | Chunk-level recovery, cross-topic HOL blocking, modular extensions |

### 3.1 `v1.2` (`IDONTWANT`) and ProbeLab Telemetry Motivation

In a `D=8` mesh, once a node receives a `131 KB` Ethereum blob sidecar, up to `D-1` neighbors may simultaneously push identical full copies before gossip metadata settles. ProbeLab's Ethereum GossipSub monitoring via Hermes sentries ([ProbeLab Ethereum GossipSub](https://probelab.io/ethereum/gossipsub/)) separates `deliver` (first copy) from `duplicated` (redundant copies) alongside `ihave`/`iwant` control traffic across `beacon_block`, `beacon_attestation_*`, and `blob_sidecar_*`, exposing duplicate amplification as the dominant bandwidth sink on large topics.

`v1.2` (`/meshsub/1.2.0`) lets a peer emit an `IDONTWANT(message_ids)` control frame immediately upon validating/receiving the first copy (or header/ID) so mesh neighbors suppress redundant full-payload forwarding.

### 3.2 `v1.3` (Partial Messages, Extensions & Per-Topic Streams)

Specified in [gossipsub-v1.3.md](https://github.com/libp2p/specs/blob/master/pubsub/gossipsub/gossipsub-v1.3.md) and tracked in the [Logos/Vac 2026 Q1 GossipSub Extensions roadmap](https://roadmap.vac.dev/p2p/ift/2026q1-nimlibp2p-gossipsub-extensions) and [Ethereum GossipSub notes](https://notes.ethereum.org/@JoshD/B1jNN2GIWx):

- **Partial Messages**: Rather than treating every published payload as an atomic all-or-nothing blob, peers exchange availability bitmaps/metadata and request only the missing parts (critical for erasure-coded blobs, PeerDAS, or large CRDT/delta snapshots).
- **Per-topic streams**: Isolates high-volume topics from latency-sensitive control topics on multiplexed transports so a bursty blob topic cannot stall small control messages.
- **Formal Extensions & Misbehavior Scoring**: Standardizes extension negotiation and explicitly penalizes protocol violations via downscoring.
- **Formal verification & simulation**: GossipSub maintains a formal ACL2s specification (`gossipsubfm/gossipsubfm`) and a Gerbil simulator (`vyzo/gerbil-simsub`) linked from the [GossipSub specs index](https://github.com/libp2p/specs/blob/master/pubsub/gossipsub/README.md).

### 3.3 Late-2026 Specification Hardening (`libp2p/specs`)

Active issues in [libp2p/specs](https://github.com/libp2p/specs/issues) show where production deployments are still tightening attack surfaces:

- **`#767` (Nov 2026)**: Bound the maximum number of message IDs permitted inside a single `IDONTWANT` control message to prevent memory/CPU exhaustion from oversized suppression frames.
- **`#734` (Aug 2026)**: **RFC 0001 OGSP (Golod-Shafarevich deterministic mesh pruning)**—exploring algebraic/deterministic mesh pruning structures to strengthen expansion and eclipse resistance beyond naive random pruning.
- **`#704`**: Avoid sending inferable partial-message state updates to reduce control-plane chatter in `v1.3`.
- **`#705`**: Enumerate and standardize extension misbehavior scoring cases.
- **`#689`**: Topic-name compression to reduce framing overhead on high-topic-count nodes.
- **`#723`**: Hybrid post-quantum Noise handshake (`X25519 + ML-KEM-768`) at the transport layer beneath GossipSub.

### 3.4 SPREAD: Publisher-Origin Privacy Without Latency Penalty

Standard GossipSub is vulnerable to first-spy/timing-based deanonymization: an adversary with many mesh connections can infer which peer originally published a message. **SPREAD** (co-developed by SSV DAO, University of Lisbon, and Logos; [libp2p 2026 Annual Report](https://libp2p.io/reports/annual-reports/2026)) adds an opt-in origin-hiding layer directly to GossipSub while avoiding the multi-hop latency penalty of full mixnets.

## 4. Implementation Landscape & Interoperability Gotchas

### 4.1 `libp2p-gossipsub 0.50.1` (Rust 2024)

Published October 19, 2026 (`MIT`, Rust 2024 edition, ~`32K` SLoC, `489,588` downloads/month, `296` dependent crates; [lib.rs/crates/libp2p-gossipsub](https://lib.rs/crates/libp2p-gossipsub)):

- Implemented as a `rust-libp2p` `NetworkBehaviour` blending meshsub and randomsub.
- **No built-in peer discovery**: Applications must compose `libp2p-kad` (Kademlia), `libp2p-identify`, or mDNS/bootstrap lists separately.
- **Documented Rust-vs-Go interop pitfalls** (critical if `fleet` or an external bridge ever speaks to Go nodes running [`go-libp2p-pubsub`](https://pkg.go.dev/github.com/libp2p/go-libp2p-pubsub)):
  1. **Topic hashing (`hash_topics`)**: `libp2p-gossipsub` defaults to raw UTF-8 topic strings (`IdentTopic`), whereas Go deployments frequently use SHA-256 + base64 hashed topics (`Sha256Topic`). Mismatched topic hashing silently partitions meshes.
  2. **Sequence numbers**: Rust generates random unsigned message sequence numbers by default, while Go uses sequential counters—meaning custom deduplication or `message_id_fn` logic must not assume monotonic sequence IDs across mixed-language fleets.

### 4.2 Go & Python Parity

- **`go-libp2p-pubsub`** ([pkg.go.dev/github.com/libp2p/go-libp2p-pubsub](https://pkg.go.dev/github.com/libp2p/go-libp2p-pubsub)): Reference implementation exposing `GossipSubID_v12 = "/meshsub/1.2.0"` and `GossipSubID_v13` extensions/partial-message hooks.
- **`py-libp2p 0.8.3`** (Nov 27, 2026; [py-libp2p release notes](https://py-libp2p.readthedocs.io/en/latest/release_notes.html)): Added `/meshsub/1.2.0` (`IDONTWANT`) support, enabling Python-based test harnesses and AI agent scripts to participate in modern GossipSub meshes without downgrading to `v1.1`.

## 5. Architectural Comparison: GossipSub `v1.2`–`v1.3` vs. `iroh-gossip` (HyParView + Plumtree)

| Dimension                               | libp2p GossipSub `v1.2`–`v1.3`                                                                 | `iroh-gossip` (HyParView + Plumtree)                                                           |
| :-------------------------------------- | :--------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------- |
| **Overlay topology**                    | Per-topic eager mesh (`D` peers) + lazy `IHAVE`/`IWANT` gossip                                 | Active/passive membership (HyParView) + eager/lazy spanning tree (Plumtree)                    |
| **Byzantine resilience**                | First-class (`P1`–`P7` peer scoring, PX backoff, violation downscoring)                        | Primarily benign/trusted or capability-gated meshes; no built-in `P1`–`P7` scoring             |
| **Large-payload handling**              | `IDONTWANT` (`v1.2`) + Partial Messages (`v1.3`)                                               | Small-to-medium broadcast messages; large blobs should move out-of-band via `iroh-blobs`       |
| **Discovery & NAT**                     | External (`kad` + `identify` + `autonat` + `dcutr`)                                            | Integrated with `iroh` endpoint discovery, QUIC hole-punching, and relays                      |
| **State-machine ergonomics**            | Coupled to `rust-libp2p` `Swarm`/`NetworkBehaviour`                                            | Pure sans-I/O protocol core with bounded slow-peer send queues                                 |
| **Privacy**                             | Opt-in SPREAD extension (or Logos/Waku mixnet)                                                 | Transport-level NodeId; no native publisher-origin hiding                                      |
| **Best fit in `developing-today/code`** | Public/untrusted interop, >64 KB multi-writer broadcasts, cross-language (Go/Python/JS) meshes | Primary `id` and `fleet` sync, trusted/semi-trusted device swarms, low-overhead Rust/QUIC apps |

## 6. Design Implications & Actionable Ideas for `id` and `fleet`

1. **Keep `iroh-gossip` as the default for `id` and `fleet`, but borrow `IDONTWANT` semantics for large delta broadcasts**: When `id` or `fleet` propagates multi-kilobyte CRDT deltas or snapshot announcements over `iroh-gossip`, keep large payloads out-of-band in `iroh-blobs` (content-addressed BLAKE3 hashes in gossip, pull chunks on demand)—the Iroh-native equivalent of GossipSub `v1.3` Partial Messages.
2. **Adopt `libp2p-gossipsub 0.50.1` only at untrusted/federated gateway boundaries**: If `id` ever exposes a public federated discovery or agent-interop topic (e.g., bridging with AGNTCY or Ethereum/Logos networks), isolate `rust-libp2p` behind a dedicated gateway process with explicit `IdentTopic` vs. `Sha256Topic` contract tests and bounded `IDONTWANT` limits (mirroring `libp2p/specs#767`).
3. **Track `v1.3` Partial Messages and SPREAD for privacy-sensitive metadata**: If `id` introduces public presence or anonymized signaling topics where publisher-origin correlation is a threat, evaluate SPREAD's low-latency origin-hiding design against Logos/Waku's mixnet approach before building bespoke onion routing.
4. **Instrument `deliver` vs. `duplicated` ratios in `fleet` telemetry**: Borrow ProbeLab's Hermes metric split (`deliver` first-copy vs. `duplicated` redundant copies vs. control-frame overhead) to tune `iroh-gossip` Plumtree eager/lazy thresholds and slow-peer send queues empirically.

## 7. Related Catalog Entries

- [rust-libp2p 0.55–0.57 (Rust 2024, Swarm, AutoNAT, DCUtR, GossipSub, Wasm Transports & Iroh Tradeoffs)](./rust-libp2p-055-to-057-2025-2026-rust-2024-modular-swarm-autonat-dcutr-gossipsub-wasm-transports-and-iroh-tradeoffs-2026.md)
- [iroh-gossip 0.10.2–0.10.3 (HyParView, Plumtree, Sans-I/O State Machine, Slow-Peer Queues & iRPC Removal)](./iroh-gossip-0102-to-0103-nov-2026-hyparview-plumtree-sans-io-state-machine-slow-peer-send-queues-and-irpc-removal-for-id-and-fleet-2026.md)
- [Waku to Logos Messaging Delivery v0.41 (RLN v2, LightPush, Filter, Store, DeMLS & libp2p Mixnet vs. iroh-gossip)](./waku-to-logos-messaging-delivery-v041-2025-2026-rln-v2-zk-spam-protection-lightpush-filter-store-demls-and-libp2p-mixnet-vs-iroh-gossip-and-p2panda-for-id-2026.md)
- [Fly.io Corrosion (cr-sqlite, Foca SWIM Gossip & Quinn QUIC Global State Mesh vs. Raft, iroh-gossip & NATS)](./flyio-corrosion-cr-sqlite-foca-swim-gossip-and-quinn-quic-global-state-mesh-vs-raft-iroh-gossip-and-nats-for-fleet-and-id-2026.md)
- [Kademlia, S/Kademlia, BEP-42 & Active Sybil/Content Eclipse Defenses in rust-libp2p & Lessons for iroh/pkarr](./kademlia-s-kademlia-bep42-and-active-sybil-content-eclipse-defenses-2025-2026-inria-sr-dht-store-disjoint-paths-in-rust-libp2p-and-lessons-for-iroh-pkarr-and-id-2026.md)
- [rust-libp2p 0.57 vs. iroh 1.0 Transport Decision for id and fleet](./rust-libp2p-057-vs-iroh-10-transport-decision-for-id-and-fleet.md)
