# Veilid (`veilid-core` `0.5.x`–`0.6.0`, 2025–2026): Onion-Routed Rust P2P, Private Routes, `VLD1` (`ML-DSA`), and Veilid+Iroh Hybrids

- **Status**: `r2` (Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [veilid-private-routes-plus-iroh-blobs-hybrid-for-id.md](./veilid-private-routes-plus-iroh-blobs-hybrid-for-id.md)
  - [iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
  - [rust-libp2p-055-to-057-2025-2026-rust-2024-modular-swarm-autonat-dcutr-gossipsub-wasm-transports-and-iroh-tradeoffs-2026.md](./rust-libp2p-055-to-057-2025-2026-rust-2024-modular-swarm-autonat-dcutr-gossipsub-wasm-transports-and-iroh-tradeoffs-2026.md)

## 1. Architecture & Protocol Primitives

**Veilid** is an MPL-2.0 Rust peer-to-peer application framework (`veilid-core`) first presented by Cult of the Dead Cow at DEF CON (August 2023) and built to provide privacy-first routing, encrypted local storage, and a distributed hash table (DHT) inside a single embeddable library ([Veilid Launch Slides](https://veilid.com/Launch-Slides-Veilid.pdf); [veilid_core Docs.rs](https://docs.rs/veilid-core/latest/veilid_core/)). Unlike transport-only libraries where every application operates its own isolated overlay, every app embedding `veilid-core` joins a shared network of equal peers (or an isolated keyed network) that relay traffic and store DHT subkeys for one another, with headless `veilid-server` nodes bolstering capacity.

- **Entrypoint & Routing Context**: Applications initialize a `VeilidAPI` handle via `api_startup` / `api_startup_json` and obtain a `RoutingContext` ([RoutingContext Docs.rs](https://docs.rs/veilid-core/latest/veilid_core/struct.RoutingContext.html)). By default, `RoutingContext` enables **Safety Routes** (sender privacy, default `1` extra hop, configurable hop count, stability vs. low-latency, ordered vs. unordered). Calling `with_safety(SafetySelection::Unsafe)` opts out for direct node-to-node RPCs.
- **Compiled Onion Routes (Safety + Private Routes)**: To hide the receiver's IP address, a destination allocates a **Private Route** (`RouteId`) and publishes its blob (typically in a DHT subkey). When a sender transmits to that `RouteId`, Veilid combines the sender's local **Safety Route** with the receiver's **Private Route** into a **Compiled Route** using per-hop payload keying so no intermediate relay knows both endpoints ([Veilid Launch Slides](https://veilid.com/Launch-Slides-Veilid.pdf)).
- **App-Level Messaging**: `RoutingContext::app_call` (bidirectional request/response) and `app_message` (unidirectional) exchange arbitrary encrypted blobs up to **`32,768` bytes** (`32 KiB`) per call over private routes ([RoutingContext Docs.rs](https://docs.rs/veilid-core/latest/veilid_core/struct.RoutingContext.html)).
- **Cryptosystem Agility (`VLD0` & `VLD1`)**: Every `HashDigest` and `PublicKey` is tagged with a 4-byte `CryptoKind`. `veilid_core` defines `VLD0` (Ed25519) and explicitly prepares **`VLD1` (`ML-DSA`)** for post-quantum signatures alongside `EncapsulationKey` KEM abstractions ([veilid_core Docs.rs](https://docs.rs/veilid-core/latest/veilid_core/)).
- **Schema-Driven DHT & Watches**: The Kademlia-style DHT exposes `create_dht_record`, `open_dht_record`, `get_dht_value`, `set_dht_value`, `inspect_dht_record`, and `watch_dht_values` (supporting up to `512` discrete subkey ranges). Multi-writer records use `SMPL` schemas where owners and authorized member writers receive guaranteed `member_watch_limit` slots while unauthenticated readers compete on a first-come `public_watch_limit` basis ([RoutingContext Docs.rs](https://docs.rs/veilid-core/latest/veilid_core/struct.RoutingContext.html)).
- **Node Capabilities**: Peers advertise fourcc flags including `VEILID_CAPABILITY_RELAY` (inbound NAT relay), `VEILID_CAPABILITY_ROUTE` (private-route forwarding), `VEILID_CAPABILITY_SIGNAL` (reverse-connect hole-punch signalling), and `VEILID_CAPABILITY_VALIDATE_DIAL_INFO` ([veilid_core Docs.rs](https://docs.rs/veilid-core/latest/veilid_core/)).

## 2. 2025–2026 Evolution & Current State

- **Release Cadence (Verified)**: `veilid-core` progressed through `0.5.4` / `0.5.5` (June 2026, integrated into OpenArchive's `save-rust`) to **`0.5.7`** (July 2026) and Homebrew's **`veilid 0.6.0`** formula, while the reference app **VeilidChat** opened its public beta in September 2026 ([OpenArchive/save-rust Releases](https://github.com/OpenArchive/save-rust/releases); [Iroh vs Veilid 2026](https://faun.dev/toolbox/iroh-vs-veilid/); [Homebrew Formulae](https://formulae.brew.sh/formula/)).
- **Real-World Hybrid Pattern (`Veilid + Iroh`)**: OpenArchive's `save-dweb-backend` and `save-rust` demonstrate a production 2026 pattern: use **Veilid** for private peer discovery, ChaCha20-Poly1305 encrypted group/repo DHT records, and `RouteId` publication, while multiplexing **Iroh** (`veilid-iroh-blobs`) blob replication tunnels over a single reused Veilid `RouteId` via `AppCall` packets (prefixed with a `u32` + 32-byte route ID) to avoid the computational cost of allocating many routes ([OpenArchive/save-dweb-backend](https://github.com/OpenArchive/save-dweb-backend)).

## 3. Design Trade-Offs & Failure Modes

| Dimension                       | Veilid (`0.5.x`–`0.6.0`)                                                                      | Iroh (`1.0`–`1.4`)                                       |
| :------------------------------ | :-------------------------------------------------------------------------------------------- | :------------------------------------------------------- |
| **Peer IP Privacy**             | Built-in Safety + Private onion routes hide both sender & receiver IPs                        | Direct QUIC hole-punching reveals peer IPs to each other |
| **Max Message / Bulk Transfer** | `32 KiB` per `AppCall` / `AppMessage`; bulk transfers require app-level chunking or tunneling | Native QUIC streams + BLAKE3/Bao verified `iroh-blobs`   |
| **API Stability**               | Pre-1.0 (`0.5.x`–`0.6.0`); breaking API and dependency pins (e.g. `hickory-resolver 0.25.2`)  | Wire- and API-stable `1.0` line (June 2026)              |
| **Audit & Ecosystem**           | MPL-2.0; site lists no completed independent third-party security audit as of late 2026       | Funded team (`n0`); growing modular protocol ecosystem   |

- **Failure Modes**:
  1. **Transient Local Readiness & Route Churn**: Production adopters (`save-rust`) had to harden CI smoke tests against transient Veilid local-readiness errors during group/repo initialization and periodically refresh published `RouteId`s on the DHT when routes expire ([OpenArchive/save-rust Releases](https://github.com/OpenArchive/save-rust/releases); [OpenArchive/save-dweb-backend](https://github.com/OpenArchive/save-dweb-backend)).
  2. **Route Allocation Overhead**: Creating dedicated private routes per stream is computationally expensive; multiplexing logical tunnels over one `RouteId` is required for throughput ([OpenArchive/save-dweb-backend](https://github.com/OpenArchive/save-dweb-backend)).
  3. **Dependency Pin Friction**: `veilid-tools 0.5.5` pinned `hickory-resolver 0.25.2`, requiring downstream Cargo workspace overrides when co-deployed with newer `iroh` crates ([OpenArchive/save-rust Releases](https://github.com/OpenArchive/save-rust/releases)).

## 4. Cross-Platform, Wasm & Android Implications

- **Mobile & Desktop**: `veilid-core` compiles natively for Linux, macOS, Windows, Android (including `i686-linux-android` / `aarch64`), and iOS, with official Flutter/Dart FFI bindings (`veilid-flutter`) and Debian/RPM server packages ([Veilid DEVELOPMENT.md](https://gitlab.com/veilid/veilid/-/blob/main/DEVELOPMENT.md); [Iroh vs Veilid 2026](https://faun.dev/toolbox/iroh-vs-veilid/)). OpenArchive's June 2026 release notes highlight Android JNI `0.22.4` compatibility and JNI initialization failure handling as real operational considerations.
- **Browser / WebAssembly**: `veilid-wasm` provides in-browser Wasm support over WebSockets/WebRTC relays, though browser nodes cannot accept raw UDP inbound connections and depend on `VEILID_CAPABILITY_RELAY` peers.

## 5. Evidence Discipline (Verified vs. Claims vs. Speculation)

- **Verified Facts**: `veilid-core` `RoutingContext` APIs (`32,768`-byte `app_call`/`app_message`, `512`-range DHT watch limit, `VLD0`/`VLD1` `CryptoKind`), `0.5.5`/`0.5.7`/`0.6.0` release progression, `VeilidChat` Sep 2026 public beta, and OpenArchive's `Veilid + iroh-blobs` tunnel architecture.
- **Vendor / Project Claims**: Veilid's launch materials characterize the network as "conceptually similar to IPFS + Tor, but faster" ([Veilid Launch Slides](https://veilid.com/Launch-Slides-Veilid.pdf)); independent peer-reviewed latency and anonymity-set benchmarks against Tor/Nym/Iroh remain scarce.
- **Speculation / Open Questions**: Whether `veilid-core` will stabilize a `1.0` wire protocol in 2027 and whether `VLD1` (`ML-DSA`) will become the default node identity suite on the public network.

## 6. Relevance to `id`, `Super`, `Fleet`, and `Launchpad`

- **`id` Optional Privacy Mode**: `id` already standardizes on `iroh 1.0` + `iroh-blobs` for fast direct QUIC sync. OpenArchive's `save-dweb-backend` proves that **Veilid does not have to replace Iroh**—it can serve as an optional opt-in onion-routed transport/discovery layer (`RouteId` + DHT rendezvous + multiplexed `AppCall` tunnel) for privacy-sensitive `id` workspaces where leaking peer IPs is unacceptable.
- **Next Step**: Evaluate the Cargo dependency graph and throughput cost of `veilid-core 0.6.x` alongside `iroh 1.0` in [veilid-private-routes-plus-iroh-blobs-hybrid-for-id.md](./veilid-private-routes-plus-iroh-blobs-hybrid-for-id.md).
