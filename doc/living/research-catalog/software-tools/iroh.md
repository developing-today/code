# Iroh P2P Networking Stack

- **Status:** `Active Baseline`
- **Category:** `software-tool`
- **Lane:** `lane-2` (`decentralization-protocols`)
- **Tracking Issue(s):** `#13926`, `#28444`, `#28057`, `#22017`, `#24811`, `#20785`
- **Related Entries:** [`blake3-bao-verified-streaming.md`](../protocols-standards/blake3-bao-verified-streaming.md), [`willow-protocol.md`](../protocols-standards/willow-protocol.md), [`http3-quic-nats.md`](../protocols-standards/http3-quic-nats.md), [`p2panda.md`](p2panda.md), [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md)
- **Tracking Issue(s):** `#13926`, `#28444`, `#28057`
- **Related Entries:** [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`id-graph-v1.md`](../protocols-standards/id-graph-v1.md), [`signed-validators-offline-audit.md`](../topics-concepts/signed-validators-offline-audit.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

Iroh is a Rust peer-to-peer networking stack built on QUIC (`quinn`). Peers are addressed by cryptographic Ed25519 node IDs (`EndpointId`), establishing direct NAT-traversed connections with relay fallback (`iroh-relay`) and content-addressed transfer (`iroh-blobs`).

## 2. Architecture / Mechanics / Specification

- QUIC connection migration and multiplexed bidirectional streams (RFC 9000).
- BLAKE3 verified streaming (`bao` / `iroh-blobs`) enabling partial range verification.
- ALPN-based protocol multiplexing per application service.
- Relay servers assist discovery and fallback when direct UDP hole-punching fails.

## 3. State of the Art & Prior Art

Comparable to libp2p, Tailscale/WireGuard DERP relays, and Hypercore/Holepunch. Strengths: minimal protocol surface, strong QUIC/TLS 1.3 defaults, and verifiable partial blob reads. Limits: UDP-restricted corporate/cellular networks require relay capacity; DDoS protection for public relays requires upstream filtering (e.g., Magic Transit / Programmable Flow Protection).

## 4. Related Entities for Recursive Discovery

- QUIC (RFC 9000 / RFC 9368 compatible version negotiation)
- BLAKE3 / Bao verified streaming
- WebTransport / HTTP/3
- Mainline DHT / PKARR DNS-like discovery

## Supplemental: Relevance to `developing-today/code`

- **Core P2P Transport (`pkgs/id/crates/`)**: Used by `id-sync`, `id-worlds`, and `id-cli` for peer sync, blob transfer, and opt-in public discovery (`#28057`, `doc/2026-12-19T05-56-12Z_feature_public_discovery/`).
- **QUIC Audit Standing Rule (`#24811`)**: `doc/20261213142000_audit_quic-migration-cid-stateless-reset/` verified zero first-party production QUIC transport overrides; any future `quinn` transport customization must reopen that audit.
- **Browser Gap (`#22017`)**: `doc/2026-12-12T07-07-14Z_design_browser_ticket_preflight/` explicitly distinguishes native Iroh availability from the browser transport gap.
- **Relay Ops & Open Gaps**: Census goal `scope-cloudflare-programmable-flow-protection-for-iroh-relays` concluded PFP applies only to the relay fleet and requires a Magic Transit Enterprise quote (no purchase today). Open work: embedded `iroh-relay` wiring inside `id serve` and DHT/discovery parity (`#28444`), plus evaluating `iroh-blobs` multiprovider `SplitStrategy` for large world/pack downloads.
- [`blake3-bao-verified-streaming.md`](../protocols-standards/blake3-bao-verified-streaming.md) — Cryptographic hash & verified streaming layer powering `iroh-blobs`.
- [`willow-protocol.md`](../protocols-standards/willow-protocol.md) — Fine-grained 3D partial sync & capability delegation layer composable over Iroh streams.
- [`http3-quic-nats.md`](../protocols-standards/http3-quic-nats.md) — RFC 9000 QUIC transport foundation and NATS messaging contrast.
- [`p2panda.md`](p2panda.md) — Alternative/complementary Rust local-first networking and group-encryption stack.
- **Queued for future Lane 2 research**: `pkarr-mainline-dht`, `webtransport-webrtc-browser-p2p`, `quic-multipath-nat-traversal`.

## 5. Primary Citations & Links

- Iroh 1.0 Roadmap (protocol decoupling, WebSocket-only relays, QUIC Multipath, `iroh-blobs` `SplitStrategy`; updated Feb 2026): https://www.iroh.computer/roadmap
- Iroh v0.35 Release Blog & 0.99-rc / 1.0 Breaking Changes (`irpc`, per-endpoint metrics, WebSocket relays, concrete errors): https://www.iroh.computer/blog/iroh-0-35-prepping-for-1-0
- `n0-computer/iroh-blobs` Changelog (updated Nov 2026): https://github.com/n0-computer/iroh-blobs/blob/main/CHANGELOG.md

### 2.2 Ecosystem Protocols

- **`iroh-blobs`**: Content-addressed blob and collection transfer powered by **BLAKE3 + Bao** verified streaming, supporting partial range fetches, resumable downloads, and **multiprovider fan-in** (`SplitStrategy`) to pull chunks concurrently from multiple peers.
- **`iroh-gossip`**: Epidemic broadcast / HyParView + PlumTree-style pub-sub over Iroh QUIC connections.
- **`iroh-docs`**: Multi-writer key-value document sync (note: explicitly marked _not_ yet ready for 1.0 parity compared to core `iroh`, `iroh-blobs`, and `iroh-gossip`).

### 2.3 Cross-Platform, WebAssembly & Android Implications

- **Browsers & WebAssembly (`#22017`)**: Browsers cannot open raw UDP sockets for direct QUIC hole-punching; Wasm builds connect over WebSocket relays (and emerging WebTransport where supported), meaning browser peers incur relay hop latency and cannot form direct browser-to-browser UDP QUIC connections without WebRTC data channels.
- **Android**: Runs natively inside Rust `cdylib`/JNI shells (`pkgs/id/android/:app` PoC), while pure-Kotlin/WebView Android apps (`:launchpad`) cannot run native Iroh UDP sockets directly and must either talk to a hosted gateway or embed a native Rust/UniFFI library.

## 3. State of the Art, Trade-Offs & Failure Modes

### Comparable Systems

- **libp2p**: Much broader multi-transport/multi-language ecosystem (IPFS, Filecoin, Ethereum), but carries heavy protocol-negotiation complexity (`multistream-select`, Yamux/Mplex legacy layers) and larger binary/maintenance surface.
- **Tailscale / WireGuard + DERP**: Excellent OS-level L3 VPN mesh, but operates at the IP/TUN layer (requiring elevated OS privileges) rather than as an embeddable user-space application library.
- **Hypercore / Holepunch**: Strong JS/bare-runtime P2P ecosystem with UDX transport; Iroh offers tighter Rust/QUIC RFC 9000 alignment and BLAKE3/Bao verified range streaming.

### Key Trade-Offs & Verified Failure Modes

1. **Symmetric NAT / UDP-Blocked Networks**: Corporate firewalls and strict CGNATs that block UDP force permanent fallback to `iroh-relay`, turning relay bandwidth and latency into the bottleneck.
2. **Public Relay DDoS Exposure**: Because public relays terminate untrusted WebSocket/UDP traffic for arbitrary peers, operating a self-hosted public relay fleet requires upstream volumetric DDoS mitigation (e.g., Cloudflare Magic Transit / Programmable Flow Protection).
3. **Rapid Pre-1.0 Breaking API Churn (Verified)**: Transitions across `0.33` → `0.35` → `0.99-rc` → `1.0` changed error types, removed TCP relays, removed X.509 certs, and split `iroh-blobs`/`iroh-gossip` into separate crates — pinning workspace versions and isolating Iroh behind an internal transport trait is essential.
4. **QUIC Connection Migration & Stateless Reset Dependence (`#24811`)**: RFC 9000 §9.5/§9.6/§10.3 CID rotation and Stateless Reset behaviors are handled internally by `quinn`; any custom transport override can silently weaken migration privacy or reset handling.

### 2.1 Connection Establishment & NAT Traversal

- **Relay-First Instant Connect, Direct Upgrade**: Inspired by Tailscale's DERP model, peers can begin exchanging encrypted QUIC frames immediately via a home `iroh-relay` WebSocket server while simultaneously running UDP hole-punching (`STUN`-like reflexive address discovery + QUIC path probing). Once a direct UDP path succeeds, QUIC seamlessly migrates traffic off the relay without breaking application streams.
- **End-to-End Encryption**: Even when traffic traverses an `iroh-relay`, the relay only sees opaque QUIC packets addressed to the destination `EndpointId`; TLS 1.3 handshake keys are verified directly against the peer's Ed25519 key.
- **Discovery Pluggability**: Supports local mDNS, PKARR / Mainline DHT DNS-like publishing, and custom application discovery resolvers.

## 2. Architecture, Mechanics & Specification

### Architectural Evolution Toward `1.0` (Verified 2025–2026)

- **Protocol Modularization**: Following `v0.35` (May 2025) and the `0.99-rc` → `1.0` roadmap (updated Feb 2026), `n0-computer` extracted `iroh-blobs`, `iroh-gossip`, and `iroh-docs` into standalone repositories/crates, narrowed core `iroh` strictly to networking/endpoints, replaced `quic-rpc` with the leaner `irpc`, dropped `iroh-node-utils` CLI helpers, and moved from `anyhow` to concrete typed errors.
- **Transport & Relay Modernization**: Deprecated raw TCP relay connections in favor of **WebSocket-only relays** (unifying native and `wasm` relay framing), removed legacy X.509 TLS certificates in favor of raw Ed25519 public-key TLS authentication, added dynamic `RelayUrl` updates and endpoint presets, and integrated **QUIC Multipath** + **QUIC NAT traversal** via `n0-computer`'s `quinn` fork.
- **Per-Endpoint Metrics & Router**: `v0.35+` moved metrics collection from a global singleton onto individual `iroh::Endpoint` instances (fixing multi-instance test/server isolation) and made `iroh::Router::spawn()` synchronous and infallible.
  **Iroh** (developed by `n0-computer`, MIT/Apache-2.0, Rust) is a peer-to-peer networking stack built on **QUIC** (`quinn`). Instead of addressing peers by volatile IP addresses or DNS names, Iroh addresses every peer by its cryptographic **Ed25519 public key** (`EndpointId` / `NodeId`), establishing direct NAT-traversed UDP/QUIC connections with automatic **relay fallback** (`iroh-relay`) and composable ALPN-multiplexed protocols (`iroh-blobs`, `iroh-gossip`, `iroh-docs`).
- **Status:** `Deep Research Complete`
- Used across 15 workspace crates in `pkgs/id/crates/` (`id-android-remote`, `id-cli`, `id-client`, `id-core`, `id-directory`, `id-events`, `id-groups`, `id-hw-shell`, `id-native-shell`, `id-store`, `id-sync`, `id-tui-shell`, `id-web`, `id-wire`, `id-worlds`) for peer sync, blob transfer, and opt-in public discovery (`#28057`), pinned in `pkgs/id/Cargo.toml` to `iroh = "1"`, `iroh-blobs = "0.103"`, `iroh-docs = "0.101"`, `iroh-gossip = "0.101"`, `iroh-mdns-address-lookup = "0.6"`, `iroh-mainline-address-lookup = "0.6"`, and `iroh-mainline-endpoint-discovery = "0.2"`.
- Census goal `scope-cloudflare-programmable-flow-protection-for-iroh-relays` concluded PFP applies only to the relay fleet and requires a Magic Transit Enterprise quote (no purchase today).
- Open gap: full production embedded `iroh-relay` server wiring inside `id serve` and DHT/discovery parity (`#28444`).
