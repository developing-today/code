# Holochain 0.6 to 0.7.2 & Kitsune2 (2025–2026): `tx5` WebRTC-to-Iroh Migration, Agent-Centric Validating DHT, Wasm Zomes, Wind Tunnel 250-Node Stress Testing & `CAL-1.0` License Boundary vs. Iroh, Willow, and p2panda

- **Catalog Lane:** Decentralization & Protocols (`research-library-lane2-b123-v1`)
- **Status:** Living research reference (late-December 2026 audit)
- **Tracking:** `Refs #20785`
- **Scope:** Architecture, release evolution (`Holochain 0.6.0` through `0.7.2`, November 2025 – December 3, 2026), **Kitsune2** networking rewrite (`0.4.0`–`0.6.0-dev.3`) and the pivotal **switch from `tx5` (WebRTC) to Iroh**, **Wind Tunnel** 250-node distributed benchmarking, Wasm `hdk`/`hdi` zome split, **`CAL-1.0` (Cryptographic Autonomy License)** obligations, failure modes, and comparisons against Iroh, Willow, p2panda, Freenet, and rust-libp2p for `developing-today/code` (`id`, `launchpad`, and `fleet`).

## Executive Summary

**Holochain** (`holochain/holochain`) is a Rust agent-centric P2P application framework where every participant maintains a local cryptographically signed **source chain** and participates in a sharded, rule-validating **DHT** governed by deterministic WebAssembly (**Wasm**) integrity and coordinator **zomes** ([Holochain Roadmap](https://www.holochain.org/roadmap/)). Between late 2025 and December 2026 (`0.6.0` -> `0.7.2`), Holochain underwent a major transport and operational inflection with direct lessons for `developing-today/code`:

1. **Migration from `tx5` (WebRTC) to Iroh (Breaking in `0.6.1`, May 2026):** After years of operating its own WebRTC-based P2P networking layer (`tx5`), Holochain integrated **Kitsune2** (`0.4.0` Dec 2025 -> `0.5.4` Nov 2026 -> `0.6.0-dev.3` Oct 2026, Rust 2024) and swapped `tx5` for an **Iroh** transport—backporting it into `0.6.1` (May 12, 2026) as a deliberate SemVer break because Iroh delivered markedly higher direct-connection rates (less relaying) and lower message loss under real NAT conditions ([Holochain Strategic Update](https://blog.holochain.org/ongoing-delivery-demonstrating-whats-next/), [Dev Pulse 154](https://blog.holochain.org/dev-pulse-154-holochain-0-6-1-is-here-and-its-smooth-like-butter/), [Kitsune2 Lib.rs](https://lib.rs/crates/kitsune2)).
2. **Holochain `0.7.0`–`0.7.2` (July – December 3, 2026) Production Hardening:** The `0.7.x` beta line shipped **per-app network infrastructure** (allowing apps to bypass default Holochain bootstrap/signal servers), **DNA migration**, **backup/restore for data and crypto keys**, explicit **connection management**, **mobile CI builds**, and **local-first environment verification**, while splitting the coordinator Wasm SDK (`holochain-hdk`) out of the monorepo ([Holochain Roadmap](https://www.holochain.org/roadmap/), [holochain/holochain-hdk](https://github.com/holochain/holochain-hdk)).
3. **Wind Tunnel Distributed Stress Testing (250 Nodes):** Rather than relying solely on unit or 3-node local tests, Holochain built **Wind Tunnel**—a Docker-orchestrated distributed test harness routinely running **250-node** scenarios measuring DHT sync latency, node spin-up speed, and host metrics, with public dashboards ([Holochain Strategic Update](https://blog.holochain.org/ongoing-delivery-demonstrating-whats-next/), [Holochain Roadmap](https://www.holochain.org/roadmap/)).
4. **Strong Copyleft + Key-Autonomy License Boundary (`CAL-1.0`):** Holochain's conductor and `hdk` are licensed under the **Cryptographic Autonomy License 1.0 (`CAL-1.0` with Combined-Work-Exception)** (whereas `holochain_zome_types` is Apache-2.0). Unlike MIT/Apache-2.0 Iroh, Willow, or p2panda, `CAL-1.0` mandates public performance source availability *plus* user cryptographic key/data autonomy—a major legal boundary before embedding Holochain crates inside `id` or `launchpad` ([holochain/holochain README](https://github.com/holochain/holochain/blob/develop/README.md), [holochain-hdk LICENSE-CAL](https://github.com/holochain/holochain-hdk/blob/main/LICENSE-CAL)).

## Release Timeline (`0.6.0` – `0.7.2`, Nov 2025 – Dec 2026)

| Version | Release Date | Verified Highlights |
| :--- | :--- | :--- |
| **Holochain 0.6.0** | Nov 19, 2025 | Kitsune2 integration, validation pipeline overhaul, membrane proofs (enforcing DHT read restrictions) & warrants (blocking rule-violating peers), conductor state & DB refactor ([Holochain Roadmap](https://www.holochain.org/roadmap/)). |
| **Holochain 0.6.1** | May 12, 2026 | **Breaking transport switch from `tx5` (WebRTC) to Iroh** (wire-incompatible with `0.6.0`); new required Iroh config parameters; fixes for cloned cell instantiation/signals, startup concurrency limits, and validation receipts for unknown authors ([Dev Pulse 154](https://blog.holochain.org/dev-pulse-154-holochain-0-6-1-is-here-and-its-smooth-like-butter/)). |
| **Holochain 0.6.2** | Jul 1, 2026 | Final `0.6.x` stability maintenance release ([Holochain Roadmap](https://www.holochain.org/roadmap/)). |
| **Holochain 0.7.0** | Jul 30, 2026 | `0.7.x` beta launch: Kitsune2 Iroh transport epic, Wind Tunnel infrastructure, data-model consistency refactor, per-app network infra, DNA migration, backup/restore, mobile CI builds, local-first validation ([Holochain Roadmap](https://www.holochain.org/roadmap/)). |
| **Holochain 0.7.1 / 0.7.2** | Oct 14 / Dec 3, 2026 | Iterative `0.7.x` stabilization; `kitsune2` `0.5.4` (Nov 21, 2026) & `0.6.0-dev.3` (Oct 28, 2026, Rust 2024); `holochain-hdk` split into standalone repository ([Holochain Roadmap](https://www.holochain.org/roadmap/), [Kitsune2 Lib.rs](https://lib.rs/crates/kitsune2), [holochain-hdk](https://github.com/holochain/holochain-hdk)). |

## Architecture Deep Dive

### 1. Agent-Centric Source Chains, Validating DHT & Wasm Zomes

Unlike global-consensus blockchains or pure document CRDTs (Automerge/Loro/Yjs), Holochain combines three layers:

- **Per-Agent Source Chain:** Each node appends signed actions/entries to its own local hash chain; no global ordering is required across unrelated agents.
- **Sharded Validating DHT:** Published entries are gossiped to neighborhood peers responsible for overlapping hash arcs. Peers execute deterministic **integrity zomes** (compiled to Wasm) to validate every incoming op against application rules; peers that author invalid ops trigger **warrants** (`0.6.0`+) that propagate across the neighborhood to block malicious actors, while **membrane proofs** gate DHT read/join access ([Holochain Roadmap](https://www.holochain.org/roadmap/)).
- **Split Integrity (`hdi`) vs. Coordinator (`hdk`) Zomes:** Application logic separates immutable validation rules (`holochain-hdi`, whose hash defines the DNA/network boundary) from upgradeable application workflows (`holochain-hdk`, split into its own repo in late 2026), with `0.7.x` adding **DNA migration** so cells can upgrade across DNA versions ([holochain-hdk](https://github.com/holochain/holochain-hdk), [Holochain Roadmap](https://www.holochain.org/roadmap/)).

### 2. Kitsune2 & The `tx5` WebRTC -> Iroh Transport Lesson

Holochain's 2026 networking pivot is a high-signal real-world data point for P2P systems engineering:

- **Why `tx5` (WebRTC) Lost:** WebRTC data channels (`tx5`) imposed heavy ICE/SDP signaling, STUN/TURN relay fragility, and dropped messages across heterogeneous consumer NATs and mobile/vault sleep-wake cycles (e.g., Flowsta Vault lock/unlock transitions) ([Dev Pulse 154](https://blog.holochain.org/dev-pulse-154-holochain-0-6-1-is-here-and-its-smooth-like-butter/)).
- **Why Iroh Won:** Switching Kitsune2's transport to **Iroh** (QUIC-based hole-punching + relay fallback) produced immediate real-world gains during the HOT-to-HoloFuel technical migration test and Unyt app testing—fewer relayed connections, fewer lost messages, and cleaner reconnect recovery—convincing the team to break `0.6.0` wire compatibility in `0.6.1` rather than wait for `0.7.0` ([Holochain Strategic Update](https://blog.holochain.org/ongoing-delivery-demonstrating-whats-next/), [Dev Pulse 154](https://blog.holochain.org/dev-pulse-154-holochain-0-6-1-is-here-and-its-smooth-like-butter/)).
- **Per-App Network Sovereignty (`0.7.x`):** Apps can now configure independent bootstrap/signal/relay infrastructure instead of relying solely on Holochain's default hosted servers.

### 3. Wind Tunnel: 250-Node P2P Chaos & Envelope Testing

Holochain's **Wind Tunnel** infrastructure (operational through `0.6.x`–`0.7.2`) runs containerized 250-node scenarios combining conductor metrics, scenario-specific metrics (sync time, spin-up speed), and host resource telemetry to map a concrete operating envelope ([Holochain Strategic Update](https://blog.holochain.org/ongoing-delivery-demonstrating-whats-next/), [Holochain Roadmap](https://www.holochain.org/roadmap/)). This directly mirrors the scale-testing gap in many smaller P2P protocols whose CI stops at 3–5 in-process peers.

## Trade-Offs, Failure Modes & Licensing Boundaries

- **SemVer / Wire-Break Volatility:** Even within a `0.6.x` minor series (`0.6.0 -> 0.6.1`), Holochain broke wire compatibility to ship Iroh, and `0.7.x` remains explicitly labeled **beta** as of December 15, 2026 (`Kitsune2 Iroh Transport` still showed remaining roadmap points in Dec 2026) ([Holochain Roadmap](https://www.holochain.org/roadmap/)).
- **Wasm & Browser Constraints:** Holochain's conductor runs native Rust + embedded SQLite/lair-keystore + Wasm zomes; browser users do not run a full Holochain conductor natively in-tab and historically rely on Holo Edge Nodes (open-source Docker containers launched in late 2025) or local companion conductors ([Holochain Strategic Update](https://blog.holochain.org/ongoing-delivery-demonstrating-whats-next/)).
- **Mobile Readiness Still Maturing:** Mobile builds are now wired into `0.7.x` CI to prevent regressions, but running a full validating DHT node with continuous gossip on Android under Doze mode remains heavier on battery and background bandwidth than thin Iroh/Willow/p2panda sync clients.
- **`CAL-1.0` Legal Surface:** Because `holochain` and `hdk` use `CAL-1.0` (network copyleft + user data/key-autonomy duties), any service hosting or redistributing Holochain components must comply with `CAL-1.0` user-data export and key-control mandates—unlike MIT/Apache-2.0 Iroh, Willow, or p2panda.

## Comparative Matrix: Holochain 0.7.2 vs. Peer P2P & Local-First Stacks

| Dimension | Holochain 0.7.2 + Kitsune2 | Iroh 1.x Modular Stack | Willow + Meadowcap (`willow25`) | p2panda `0.8.3` | Freenet `1.0` (`freenet-core`) |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Core Model** | Agent source chains + Wasm-validating sharded DHT | Endpoint-to-endpoint QUIC + modular blobs/gossip/docs | 3D range-based set reconciliation + capability tokens | Modular append-only logs, spaces & encryption | Wasmtime contracts/delegates + small-world routing |
| **Transport (2026)** | **Iroh** (replaced `tx5` WebRTC in `0.6.1`) | Native QUIC (`noq`) + relay v3 + PQ X25519MLKEM768 | Transport-agnostic (pairs with Iroh via `iroh-willow`) | Pluggable (Iroh / local / offline transports) | PQ QUIC + Plumtree pub/sub |
| **Browser / Android** | Native conductor (mobile CI in 0.7); browser via Edge Node | Rust + UniFFI Android/Swift + Wasm relay/WebTransport | Rust/Go (`gomobile`) + lightweight offline drops | Rust + UniFFI (gaps tracked in `0.8.3`) | Native node + local web UI |
| **Scale Testing** | **Wind Tunnel** (250-node Docker telemetry harness) | Iroh simulation & relay load tests | Conformance test vectors | Unit/integration & reflection | Small-world network simulations |
| **License** | **`CAL-1.0`** (core/`hdk`); Apache-2.0 (`zome_types`) | MIT / Apache-2.0 | CC0 / MIT / Apache-2.0 | MIT / Apache-2.0 | LGPL-3.0 / MIT (mixed) |

Related catalog references: [Iroh 1.5–1.7 PQ & Relay v3](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md), [Iroh 1.0 Wire/API Stability & NAT Traversal](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md), [Willow Protocol & Meadowcap Final 2026](./willow-protocol-and-meadowcap-final-2026-3d-rbsr-lcmux-drop-format-and-willow25-2026.md), [p2panda 0.8.3 Pre-1.0 Gate](./p2panda-083-dec-2026-supervisor-actors-unified-core-rng-uniffi-gaps-and-reflection-v06-pre-10-gate-2026.md), [Freenet 1.0 Wasmtime Contracts](./freenet-10-and-freenet-core-v02178-dec-2026-wasmtime-contracts-delegates-plumtree-pq-quic-and-small-world-routing-vs-iroh-and-willow-for-id-and-launchpad-2026.md), and [rust-libp2p 0.55–0.57 vs. Iroh](./rust-libp2p-055-to-057-2025-2026-rust-2024-modular-swarm-autonat-dcutr-gossipsub-wasm-transports-and-iroh-tradeoffs-2026.md).

## Concrete Relevance to `developing-today/code`

1. **Strong External Validation of `id`'s Iroh-First Transport Bet:** Holochain's real-world migration off WebRTC (`tx5`) onto **Iroh**—and its willingness to break `0.6.0` wire compatibility to get Iroh's NAT traversal and message-delivery gains immediately—strongly validates `id`'s choice of Iroh as the foundational P2P transport over WebRTC-first stacks.
2. **Adopt Wind-Tunnel-Style 100–250 Node Envelope Testing for `id` & `fleet`:** Rather than adopting Holochain's `CAL-1.0` conductor (whose DHT gossip overhead and license obligations do not fit `id`'s lean local-first/Android model), `developing-today/code` should borrow Holochain's **Wind Tunnel** pattern: containerized multi-node scenarios measuring direct-vs-relayed connection ratio, sync convergence time, and reconnect behavior across simulated sleep/wake and NAT churn.
3. **Warrant & Membrane-Proof Pattern for Untrusted Sync Groups:** Holochain `0.6.0`'s clean separation of **membrane proofs** (admission/read gating) and **warrants** (cryptographic proof of validation-rule violation broadcast to quarantine misbehaving peers) is a reusable design pattern for Willow/Keyhive/Iroh-based multi-writer spaces in `id` and `launchpad`.

## Primary Sources & Verification Notes

- **Verified Primary Sources:**
  - [Holochain Development Roadmap (`0.6.0`–`0.7.2`, updated Dec 15, 2026)](https://www.holochain.org/roadmap/)
  - [Holochain Blog — Ongoing Delivery & Demonstrating What's Next (May 6, 2026)](https://blog.holochain.org/ongoing-delivery-demonstrating-whats-next/)
  - [Holochain Dev Pulse 154 — Holochain 0.6.1 & Iroh Transport Switch (June 11, 2026)](https://blog.holochain.org/dev-pulse-154-holochain-0-6-1-is-here-and-its-smooth-like-butter/)
  - [Kitsune2 Crate Releases (`0.4.0`–`0.6.0-dev.3`) on Lib.rs](https://lib.rs/crates/kitsune2)
  - [holochain/holochain README (`CAL-1.0` License)](https://github.com/holochain/holochain/blob/develop/README.md)
  - [holochain/holochain-hdk Repository & `LICENSE-CAL`](https://github.com/holochain/holochain-hdk)
- **Vendor Claims vs. Independent Verification:** Qualitative reliability gains of Iroh over `tx5` (fewer relays, fewer lost messages, multi-week stability in Flowsta Vault and Unyt testing) are reported by Holochain and partner teams; quantitative Wind Tunnel p95 sync-latency curves for `0.7.2` on 250 nodes were not independently reproduced in this producer-only run.
