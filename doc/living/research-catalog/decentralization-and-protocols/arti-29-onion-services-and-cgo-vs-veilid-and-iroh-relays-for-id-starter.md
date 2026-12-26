# Arti 2.9 Onion Services & CGO vs. Veilid Private Routes and Iroh Relays for `id`

- **Slug**: `arti-29-onion-services-and-cgo-vs-veilid-and-iroh-relays-for-id-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (Deep Research & Hybrid Transport Architecture)
- **Created**: `2026-12-23`
- **Last Verified**: `2026-12-26`
- **Next Refresh**: `2027-03-26`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [Arti 1.4.6–2.9.0 Rust Tor, CGO, Conflux & Relay Milestone](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md)
  - [Veilid 0.5–0.6 Rust Onion-Routed P2P & Private Routes](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)
  - [Yggdrasil 0.5.15 Ironwood IPv6 Mesh & Security Hardening](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)
  - [`iroh 1.4.0`, `irpc 1.0` & `iroh-blobs` for `id` Sync Transport](../software-tools/iroh-1-4-blobs-irpc-for-id-sync-transport.md)

## 1. Architecture & Protocol Evolution

Choosing a transport overlay for **`id`** and **`Fleet`** requires separating two fundamentally different security goals: **high-throughput NAT-traversed sync** versus **metadata-resistant rendezvous and censorship-resistant out-of-band access**.

- **Arti `2.9.0` (Dec 1, 2026, Rust Tor)**: Embeds a full Tor client and Onion Services v3 (`tor_hsservice::OnionServiceConfigBuilder`, 32-byte Ed25519 `HsId` encoded with SHA3 `.onion checksum`) directly inside a Rust Tokio process without spawning a separate C `tor` daemon ([Tor Blog — Arti 2.9.0](https://blog.torproject.org/arti_2_9_0_released/), [Building P2P over `arti-client`, Jun 2026](https://dev.to/mdenda/building-a-p2p-chat-over-tor-with-rusts-arti-client-39nf)). Arti `2.9.0` advances relay and directory-authority consensus computation, while **Counter Galois Onion (CGO)** replaces Tor's malleable `tor1` AES-128-CTR relay encryption to stop active **tagging attacks** (where an adversary XORs a known marker onto a relay cell at one end and observes it at the other to confirm controlling both circuit endpoints) ([Tor Project — Introducing CGO](https://blog.torproject.org/introducing-cgo/)).
- **Veilid (`0.5`–`0.6`, Rust Onion-Routed P2P)**: Provides DHT-native **Private Routes** (multi-hop onion-routed UDP/TCP/WebSocket messaging) with built-in distributed storage and post-quantum-ready `VLD1` (`ML-DSA`) roadmap, without relying on Tor's centralized directory authorities ([Veilid Companion Deep Dive](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)).
- **Iroh (`1.x`, Rust QUIC P2P + Relays)**: Dials 32-byte Ed25519 Node IDs via direct UDP hole-punching (`noq` QUIC) with stateless HTTPS `:443` relay fallback; offers zero onion anonymity (relays see peer IP ↔ Node ID metadata) in exchange for near-line-rate throughput and `< 50 ms` direct RTT ([Iroh 1.4 Companion](../software-tools/iroh-1-4-blobs-irpc-for-id-sync-transport.md)).

## 2. Latency, Anonymity & Operational Comparison Matrix

| Dimension                           | Arti `2.9+` (Onion Services v3 + CGO + Conflux)                                                                         | Veilid (`0.5`–`0.6` Private Routes)                                         | Iroh (`1.x` Direct QUIC + Relay)                                     |
| :---------------------------------- | :---------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------- | :------------------------------------------------------------------- |
| **Anonymity Set & Model**           | Strongest: 6-hop mutual-anonymity rendezvous across Tor's 4M+-user network                                              | Moderate: DHT-routed private routes; smaller active node set than Tor       | None (endpoint IPs visible to direct peers & relay operators)        |
| **Cryptographic Tamper Resistance** | **CGO** closes `tor1` AES-CTR tagging attacks + adds forward secrecy                                                    | End-to-end encrypted private-route envelopes + `VLD1` roadmap               | TLS 1.3 (RFC 7250 Raw Public Keys) over QUIC                         |
| **Typical RTT & Throughput**        | High RTT (hundreds of ms to ~1–2 s circuit setup); Conflux improves bulk throughput                                     | Moderate-to-high RTT (multi-hop UDP/TCP); suited for control/small payloads | Lowest RTT (direct LAN/WAN); line-rate `iroh-blobs` BLAKE3 streaming |
| **Maturity / Security Caveat**      | Client audited (7aSecurity, Dec 2025); **Onion Services explicitly marked experimental** vs. C-Tor (`arti-client` docs) | Rapidly evolving P2P network; smaller operational footprint                 | `Iroh 1.0+` frozen wire protocol & SemVer Rust API                   |
| **Firewall / NAT Traversal**        | Works behind strict NATs with zero port forwarding; TCP `:443`/bridges                                                  | UDP/TCP/WS hole-punching + relay nodes                                      | UDP hole-punching + HTTPS `:443` relay fallback                      |
| **Best Role in `id` / `Fleet`**     | Homelab out-of-band `.onion` SSH rescue & high-sensitivity metadata-private bootstrap                                   | Optional decentralized DHT rendezvous where Tor is blocked or unwanted      | Primary bulk data plane (`iroh-blobs`, `iroh-gossip`, `irpc`)        |

## 3. Hybrid Transport Routing Policy for `id`

Rather than forcing bulk blob sync through 6-hop onion circuits (which wastes Tor network bandwidth and ruins UX) or exposing sensitive control-plane bootstrap over plain IP relays, `id` should implement a **two-tier policy-routed transport**:

1. **Tier 1 — Metadata-Sensitive Control & Rescue Plane (`Arti 2.9+` / optional `Veilid`)**:
   - **Homelab Out-of-Band SSH/Admin Rescue**: Run an Onion Service v3 endpoint on `Fleet` homelab nodes (zero open router ports, hides home ISP IP, reachable even if DNS/Cloudflare Tunnel/Tailscale fails). Note: until Tor Project removes the experimental label on Arti Onion Services for security-critical workloads, keep C-Tor as a fallback option for high-threat anonymity use cases ([dev.to `arti-client` Notes](https://dev.to/mdenda/building-a-p2p-chat-over-tor-with-rusts-arti-client-39nf)).
   - **Private Peer Introduction**: Exchange short-lived `id` invite capabilities or signed Iroh Node ID tickets over Arti `.onion` or Veilid Private Routes when users explicitly select "Private Bootstrap" mode.
2. **Tier 2 — Bulk Data Plane (`Iroh 1.x` + `iroh-blobs`)**:
   - Once peers are authorized via `EndpointHooks` allowlists, stream large media, SQLite snapshots, and CRDT deltas over direct QUIC (`iroh-blobs`)—keeping latency low and mobile radio wakeups short.

## 4. Android Embedding Footprint & Wasm Constraints

- **Android (`arti-mobile-ex` vs. Iroh)**: Embedding `arti-client` into Android via Rust JNI/UniFFI is supported by the Guardian Project's [`arti-mobile-ex`](https://github.com/guardianproject/tormobiledev/blob/main/tor-on-android/arti-mobile-on-android.md), eliminating legacy C-Tor daemon IPC fragility. However, shipping **both** `arti-client` (plus its consensus cache, SQLite/state store, and crypto crates) and `iroh` inside the same Android `.so` increases APK size and background battery cost (circuit maintenance and consensus refreshes wake the cellular radio). In `id` Android, gate `arti-client` behind an **opt-in feature / on-demand session** (started only for private bootstrap or homelab rescue) rather than keeping persistent background Tor circuits open 24/7, and ensure the unified `.so` passes the [Android 16 KB ELF/RELRO CI gate](../languages-apps-runtimes/android-16kb-alignment-ci-gate-for-id-and-roc-arcade.md).
- **Wasm / Browser**: Neither `arti-client` nor raw UDP Iroh can open raw sockets directly inside browser Wasm; browser `Launchpad` / `id` web clients must terminate Arti/Iroh at a local native daemon or `Fleet` gateway over WebSockets/WebTransport.

## 5. Failure Modes & Mitigations

- **Experimental Arti Onion Services Status**: `arti` documentation explicitly marks Onion Services as experimental and not yet at full security parity with C-Tor—never market Arti `.onion` hosting in `id` as equivalent to hardened C-Tor for life-safety threat models until upstream promotes it to stable ([dev.to `arti-client` Notes](https://dev.to/mdenda/building-a-p2p-chat-over-tor-with-rusts-arti-client-39nf)).
- **Correlation Across Hybrid Tiers**: Bootstrapping over Arti `.onion` and then immediately dialing the same peer over direct Iroh QUIC exposes both IPs to network observers and each other—make the privacy boundary explicit in `id` UI ("Private Mode: Onion-Only" vs. "Fast Mode: Direct QUIC").
- **Directory Consensus Cold-Start**: Cold-starting `arti-client` on mobile downloads consensus/microdescriptors before building circuits; cache consensus state across app restarts to cut bootstrap latency.

## 6. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Arti 2.9.0` release date (`2026-12-01`) and relay/directory-authority consensus progress (`blog.torproject.org/arti_2_9_0_released/`); CGO's defense against `tor1` AES-128-CTR malleability/tagging attacks (`blog.torproject.org/introducing-cgo/`); `arti-mobile-ex` Android Rust embedding workflow (`github.com/guardianproject/tormobiledev`); and `arti-client` Onion Service v3 API (`tor_hsservice`, 32-byte Ed25519 `HsId`, SHA3 checksum) plus explicit experimental status (`dev.to/mdenda/building-a-p2p-chat-over-tor-with-rusts-arti-client-39nf`).
- **Speculation / Pending In-Repo Benchmarks**: Exact Android APK MB delta (`arti-client` vs. `iroh` alone), mobile battery mAh/hour under idle circuit keepalive, and live RTT comparisons on Drew's homelab remain to be measured in a dedicated Android/Nix test harness.

## 7. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`id`**: Default to `Iroh 1.x` for fast sync; add opt-in `arti-client` (`2.9+`) for metadata-private invites and strict-NAT fallback, with an explicit UI boundary preventing accidental IP-leaking fallback from Onion-Only mode to direct QUIC.
- **`Fleet` (Homelab)**: Deploy an Onion Service v3 endpoint for out-of-band SSH/admin rescue on Threadripper Talos/NixOS nodes independent of DNS and ISP port forwarding.
- **`Super`, `Launchpad` & `Roc`**: Keep transport anonymity out of Roc plugins and browser Wasm; route all network calls through `id`/`Fleet` host capabilities.

## 8. Primary Citations

- [The Tor Project — `Arti 2.9.0` Released (Dec 1, 2026)](https://blog.torproject.org/arti_2_9_0_released/)
- [The Tor Project — Counter Galois Onion (CGO): Improved Encryption for Tor Circuit Traffic (Nov 24, 2025)](https://blog.torproject.org/introducing-cgo/)
- [Guardian Project — Arti Mobile on Android (`arti-mobile-ex`)](https://github.com/guardianproject/tormobiledev/blob/main/tor-on-android/arti-mobile-on-android.md)
- [Building a P2P Chat over Tor with Rust's `arti-client` (Jun 23, 2026)](https://dev.to/mdenda/building-a-p2p-chat-over-tor-with-rusts-arti-client-39nf)
- [Companion Deep Dive — Arti `1.4.6`–`2.9.0`](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md)
