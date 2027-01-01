# HyperDHT `v6.37.0`, Hyperswarm & `libudx` (2025–2026): Kademlia NAT Hole-Punching, Birthday-Paradox Probing, Noise Secret-Stream, Blind Relays, Mobile Suspend Lifecycle, and Comparison vs. Iroh and `libp2p` for `id` & Fleet

- **Status**: Living research catalog entry (`r2`)
- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`doc/living/research-catalog/decentralization-and-protocols/`)
- **Program / Tracking Refs**: `Refs #20785`
- **Snapshot Date**: 2027-01-01
- **License Verification**: `holepunchto/hyperdht` (`MIT`), `holepunchto/hyperswarm` (`MIT`), `holepunchto/libudx` & `holepunchto/udx-native` (`Apache-2.0`)

---

## 1. Executive Summary

The **Holepunch / Hyperswarm** networking stack—layered from **`libudx`** (a zero-handshake, zero-encryption, congestion-controlled multiplexed UDP stream transport in C, `Apache-2.0`) through **`HyperDHT`** (`v6.37.0`, Dec 2026, `MIT`, built on `dht-rpc`) up to **`Hyperswarm`** (`MIT`) and **`protomux-rpc-client`**—represents a distinct, production-deployed alternative to **Iroh** (`QUIC` + `iroh-relay` + `Pkarr`) and **`libp2p`** (`AutoNAT` / `DCUtR`) for peer-to-peer NAT traversal and encrypted streaming ([HyperDHT Pear Docs](https://docs.pears.com/p2p/reference/building-blocks/hyperdht/), [HyperDHT GitHub](https://github.com/holepunchto/hyperdht), [libudx GitHub](https://github.com/holepunchto/libudx)).

Instead of relying on centralized STUN/TURN farms or monolithic QUIC handshakes, **HyperDHT** turns reachable Kademlia DHT nodes themselves into decentralized NAT-observation and punch-coordination facilitators. Peers classify their NAT behavior into three operational buckets (**`OPEN`**, **`CONSISTENT`**, **`RANDOM`**), coordinate simultaneous UDP hole-punching (escalating to multi-socket **birthday-paradox probing** for `RANDOM`-vs-`CONSISTENT` pairs and **blind ciphertext relays** when both sides are `RANDOM`), and upgrade the punched UDP path into a **Noise-encrypted `libudx` stream** (`XChaCha20-Poly1305` via libsodium secretstream) ([Discord-Linux P2P & NAT](https://discord-linux.com/docs/p2p/), [Holepunch Stack](https://discord-linux.com/docs/p2p/stack)).

For **`id`**, **Fleet**, and **Super**, studying HyperDHT `v6.35–v6.37` alongside `libudx` yields three immediately transferable engineering lessons: (1) **ephemeral-to-persistent adaptive DHT promotion** and non-blocking **`suspend()`/`resume()` mobile lifecycle semantics** (fixed in `v6.35.0`), (2) **clean separation of reliable UDP framing (`libudx`) from cryptographic session setup (Noise)**, and (3) **realistic consumer vs. corporate relay-fallback ratios** (~95% direct / ~5% relayed reported on consumer networks, higher behind corporate symmetric NATs).

---

## 2. Layered Protocol Architecture

### 2.1 `libudx` & `udx-native`: Minimal Reliable Multiplexed UDP (`Apache-2.0`)

- **Design Philosophy**: [`holepunchto/udx-native`](https://github.com/holepunchto/udx-native) explicitly defines UDX as _"a transport protocol, made only for peer-to-peer networking. No handshakes. No encryption. No features."_ Rather than bundling TLS 1.3 and connection migration into the transport like QUIC, `libudx` provides only reliable, ordered, multiplexed, congestion-controlled streams and raw datagrams over a shared UDP socket—so hole-punching coordination and Noise handshakes can compose cleanly above or alongside it.
- **Implementation & Active Maintenance (Dec 2026)**:
  - Core C library [`holepunchto/libudx`](https://github.com/holepunchto/libudx) (`Apache-2.0`, built via `bare-make` for Node.js, Bare runtime, and standalone static/dynamic libraries) remains actively maintained (e.g., commit `8092cea`, _"generate 1 rtt sample per ACK (#332)"_, Dec 2026) with Address/Memory/Undefined/Leak/Thread sanitizer build targets.
  - Exposes dual-stack binding (`::` with IPv4 fallback), per-packet `TTL` control, stream-level `firewall(socket, port, host)` hooks, `mtu-exceeded` events, explicit `flush()` acknowledgement barriers, and live OS `networkInterfaces()` watchers for mobility ([udx-native README](https://github.com/holepunchto/udx-native)).
  - **Rust Ecosystem**: A Rust `libudx` crate (`1.7.3` on [Docs.rs](https://docs.rs/crate/libudx/latest/source/README.md)) documents **BBR congestion control** support and UDX protocol interoperability, though Holepunch's primary production runtime remains C `libudx` + JS/Bare (`Pear`).

### 2.2 `HyperDHT` (`v6.37.0`) & `dht-rpc`: Keyed Discovery, Adaptive Persistence & Mobile Lifecycle

- **Key-Addressed Servers & Topic Discovery**: Built atop `dht-rpc` (a Kademlia derivative descended from BitTorrent Mainline DHT; compare [BitTorrent Mainline DHT & Pkarr](./bittorrent-mainline-dht-mainline-8-dht-700-and-pkarr-81-2025-2026-bep-44-server-mode-dos-limits-pkarr-relay-2-pktap-android-uniffi-and-iroh-170-for-id-and-fleet-2026.md)), HyperDHT lets a server listen directly on an **Ed25519 keypair** (`server.listen(keyPair)`) and clients dial by raw public key (`node.connect(publicKey)` in buffer, hex, or z-base32), while also supporting 32-byte topic `announce`/`lookup` and `immutablePut`/`immutableGet` DHT records ([HyperDHT GitHub](https://github.com/holepunchto/hyperdht)).
- **Bootstrap & Private-Mesh Isolation**: Defaults to public commons bootstrap nodes (`88.99.3.86@node1.hyperdht.org:49737`, `142.93.90.113@node2.hyperdht.org:49737`, `138.68.147.8@node3.hyperdht.org:49737`) using a `[suggested-IP@]<host>:<port>` syntax that skips DNS lookups when IP hints work. Passing `bootstrap: []` spins up a fully isolated private DHT for LAN/Fleet/homelab deployments ([HyperDHT GitHub](https://github.com/holepunchto/hyperdht)).
- **Adaptive Ephemeral-to-Persistent Promotion**: By default, a HyperDHT node starts **ephemeral** (participating as a client without polluting remote routing tables) and promotes to **persistent** (`node.on('persistent')`) only after proving uptime and external reachability; sleeping reverts the node back to ephemeral ([HyperDHT Pear Docs](https://docs.pears.com/p2p/reference/building-blocks/hyperdht/)).
- **`v6.35.0` → `v6.37.0` Non-Blocking Mobile Suspend & Shutdown Fixes (2026)**:
  - Before `v6.35.0`, calling `node.suspend()` or `server.close()` waited for any in-progress initial `listen()` announce to complete and retried every relay unannounce—causing multi-second stalls on lossy mobile networks during OS backgrounding.
  - From `v6.35.0` onward (documented against `v6.37.0`, Dec 2026), `suspend()` and `close()` immediately abort in-flight initial announces and issue single-attempt unannounces to relays, while `unannounce(..., { force: true })` suppresses retries across both lookup and unannounce phases ([HyperDHT Pear Docs](https://docs.pears.com/p2p/reference/building-blocks/hyperdht/)).

### 2.3 NAT Classification, Hole-Punching & Blind Relaying

HyperDHT abandons legacy RFC 3489 cone/symmetric labels in favor of three behavioral firewall classes observed directly by DHT peers ([Discord-Linux P2P & NAT](https://discord-linux.com/docs/p2p/), [Holepunch Stack](https://discord-linux.com/docs/p2p/stack)):

| Local vs. Remote NAT Class                                         | Punch Strategy                                                                                       | Data Plane                                  |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------------------------------- | ------------------------------------------- |
| **Either `OPEN`** (no NAT)                                         | Direct connect (`fastOpen` or `shareLocalAddress` on same LAN)                                       | Direct UDP → `libudx` + Noise stream        |
| **`CONSISTENT` ↔ `CONSISTENT`** (stable external port)             | Timed simultaneous UDP hole-punch coordinated by nearby DHT nodes                                    | Direct UDP → `libudx` + Noise stream        |
| **`RANDOM` ↔ `CONSISTENT`** (one side jumps ports per destination) | Multi-socket **birthday-paradox probing** (governed by `randomPunchInterval`, default `20000 ms`)    | Direct UDP if probe lands; else blind relay |
| **`RANDOM` ↔ `RANDOM`** (both symmetric / unpredictable)           | **Blind relay** via helper peer (`relayThrough` option); relay forwards opaque Noise ciphertext only | Relayed UDP → `libudx` + Noise stream       |

- **Encryption & Handshake**: Once the path opens (or via DHT signaling), peers run a **Noise handshake** (Noise IK over DHT signaling / Noise XX session establishment depending on key-knowledge mode, exposing `socket.remotePublicKey` and `socket.handshakeHash`) and encrypt all subsequent stream bytes with **`XChaCha20-Poly1305`** (`libsodium` secretstream) ([Network World, Mar 2026](https://www.networkworld.com/article/4151294/an-unstoppable-web-is-a-reality-that-tether-is-orchestrating.html), [Holesail HN Architecture Note](https://news.ycombinator.com/item?id=46172495), [HyperDHT Pear Docs](https://docs.pears.com/p2p/reference/building-blocks/hyperdht/)).
- **Direct vs. Relayed Ratio (Vendor Claim)**: Holepunch reports roughly **95% direct** and **5% relayed** connections on typical consumer networks, with corporate symmetric-NAT clusters pushing the relay rate higher—meaning applications must treat blind relay as a first-class fallback rather than an error ([Discord-Linux P2P & NAT](https://discord-linux.com/docs/p2p/)).

### 2.4 `Hyperswarm`, `blind-pairing` & `protomux-rpc-client`

- **`Hyperswarm`** (`MIT`): High-level 32-byte topic discovery (`swarm.join(topic, { server, client, limit })`), direct key dialing (`swarm.joinPeer(noisePublicKey)`), single-connection multiplexing per `PeerInfo` across multiple shared topics, and paired `swarm.suspend()` / `swarm.resume()` lifecycle hooks ([Hyperswarm GitHub](https://github.com/holepunchto/hyperswarm)).
- **`blind-pairing`**: Zero-knowledge-style device/member onboarding over HyperDHT where an invite carries a capability key (and optional direct peer hints so pairing works even without global DHT reachability) ([blind-pairing GitHub](https://github.com/holepunchto/blind-pairing)).
- **`protomux-rpc-client`**: Lazy-connecting RPC client over HyperDHT with jittered reconnection backoff (`[5000, 15000, 60000, 300000]` ms), `maxConcurrentPerService` (default `16`), `relayThrough` hooks, and optional capability-key verification ([protomux-rpc-client GitHub](https://github.com/holepunchto/protomux-rpc-client)).

---

## 3. Architectural Comparison: HyperDHT/`libudx` vs. Iroh vs. `libp2p`

| Dimension                       | Holepunch (`HyperDHT v6.37` + `libudx`)                                                    | Iroh (`iroh-net` + `quinn` + `iroh-relay`)                                                                                                                                                                                                             | `libp2p` (`AutoNAT` + `DCUtR` + `QUIC`)         |
| ------------------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------------------------------------------- |
| **Transport Layer**             | Custom `libudx` (C, `Apache-2.0`; no built-in handshake/TLS)                               | Standard **QUIC** (Rust `quinn` / TLS 1.3; compare [QUIC Multipath & Rust QUIC](./draft-ietf-quic-multipath-rfc-10069-and-rust-quic-implementations-2026.md))                                                                                          | Standard **QUIC** / WebRTC / TCP                |
| **Crypto Layer**                | **Noise** + `XChaCha20-Poly1305` (`libsodium` secretstream)                                | TLS 1.3 (Ed25519 NodeId auth)                                                                                                                                                                                                                          | TLS 1.3 or Noise XX                             |
| **Discovery & Signaling**       | Built-in Kademlia **`HyperDHT`** (`dht-rpc`)                                               | **Pkarr** (Mainline DHT) / DNS / mDNS + Relay                                                                                                                                                                                                          | Kademlia DHT / mDNS / Rendezvous                |
| **NAT Traversal**               | DHT-coordinated UDP punch + **birthday probing** + **blind peer relays**                   | **Relay-first** (`iroh-relay` HTTPS/WebSocket upgrade) + QUIC hole-punch upgrade                                                                                                                                                                       | AutoNAT v2 + Circuit Relay v2 + DCUtR           |
| **Browser / Wasm**              | **Requires UDP sockets** (native/Pear/Bare; browser needs WebRTC bridge)                   | Browser via WebRTC/relay bridges (compare [Holochain Kitsune2 Iroh Migration](./holochain-06-to-07-and-kitsune2-2025-2026-tx5-webrtc-to-iroh-migration-agent-centric-dht-wasm-zomes-wind-tunnel-and-cal-10-license-vs-iroh-and-willow-for-id-2026.md)) | Native WebTransport / WebRTC-direct in browsers |
| **Primary Runtime & Ecosystem** | C (`libudx`) + JS / Bare / Pear (iOS/Android via Pear; Rust `libudx` secondary)            | **Pure Rust** (first-class Nix, Android UniFFI, Cargo)                                                                                                                                                                                                 | Multi-language (Go, Rust, JS)                   |
| **Governance & Standards**      | Holepunch / Tether-funded; non-IETF proprietary-evolution open source (`MIT`/`Apache-2.0`) | n0 (`Apache-2.0 OR MIT`), IETF QUIC/TLS                                                                                                                                                                                                                | Protocol Labs / community specs + IETF QUIC     |

---

## 4. Failure Modes, Cross-Platform & Security Trade-Offs

1. **Non-Standard Transport Audit Surface**: Unlike IETF QUIC (`quinn`, `s2n-quic`, `quiche`; compare [AWS `s2n-quic` vs. `quinn` & `quiche`](./aws-s2n-quic-193-kani-harnesses-vs-quinn-rs-and-cloudflare-quiche-for-id-and-fleet-2026.md)), `libudx` is a bespoke C UDP transport without RFC standardization or formal verification harnesses; any memory-safety bug in C `libudx` sits directly on the untrusted internet packet boundary.
2. **UDP-Blocked Enterprise Networks**: Because `HyperDHT` and `libudx` are UDP-native, restrictive corporate firewalls that drop all outbound UDP (allowing only TCP/443 HTTPS) break both direct punches and UDP blind relays—whereas Iroh's HTTP/TLS-based `iroh-relay` (and TURN-over-TLS on 443) still connects.
3. **Browser / Wasm Constraint**: Native `HyperDHT` cannot run directly inside standard browser sandboxes due to raw UDP socket requirements; browser clients need a WebRTC bridge or gateway ([OpenHaven Hyperswarm](https://openhaven.net/protocols/hyperswarm/)).
4. **DHT Bootstrap & Eclipse Risk**: Running on public commons bootstrap nodes (`node1–3.hyperdht.org`) introduces a bootstrap availability dependency unless applications embed fallback peer hints (as `blind-pairing` does) or operate private `bootstrap: []` DHTs for Fleet/homelab meshes.
5. **Dual-Stack & Mobile Sleep Traps**: Mobile OS backgrounding rapidly invalidates NAT pinholes; `HyperDHT v6.35+`'s non-blocking `suspend()`/`resume()` and `libudx`'s `networkInterfaces()` watcher are mandatory patterns to avoid multi-second UI freezes and stale routing-table pollution.

---

## 5. Concrete Relevance to `id`, Fleet, Super & Launchpad

1. **Keep Iroh as Primary Rust Transport—Adopt HyperDHT's Operational Patterns**: For `developing-today/code`'s Rust-first, Nix/Android/Cloudflare stack, **Iroh** remains the stronger primary transport (pure Rust memory safety, standard QUIC/TLS 1.3, TCP/443 relay survival behind corporate firewalls, and seamless integration with `iroh-blobs`/`Automerge`/`Willow`). Do **not** swap Iroh for JS/C `HyperDHT`.
2. **Adopt Three Concrete Patterns from HyperDHT `v6.37` into `id` & Fleet**:
   - **Non-Blocking Mobile `suspend()` / `resume()`**: Mirror `HyperDHT v6.35+`'s single-attempt best-effort unannounce and immediate abort of in-flight announces when `id` or Fleet Android clients enter Doze/background mode.
   - **Suggested-IP Bootstrap Hints (`[suggested-IP@]<host>:<port>`)**: Allow Fleet/Super bootstrap configs to pair DNS hostnames with pinned fallback IP hints so nodes survive transient DNS outages without hardcoding raw IPs forever.
   - **Capability-Scoped `blind-pairing` Onboarding**: Borrow Holepunch's invite-with-embedded-peer-hints pattern for offline-tolerant device pairing in `id` when global discovery is unreachable.
3. **Benchmark `RANDOM`-vs-`CONSISTENT` Birthday-Paradox Probing**: Evaluate whether adding bounded birthday-paradox UDP probing alongside Iroh's relay-first hole-punching reduces relay traffic for symmetric-NAT Fleet edge nodes without triggering ISP/firewall port-scan rate limits.

---

## 6. Related Entries in This Catalog

- [BitTorrent Mainline DHT, `mainline`/`dht` & Pkarr `8.1` (2025–2026)](./bittorrent-mainline-dht-mainline-8-dht-700-and-pkarr-81-2025-2026-bep-44-server-mode-dos-limits-pkarr-relay-2-pktap-android-uniffi-and-iroh-170-for-id-and-fleet-2026.md)
- [BitTorrent v2 (BEP-52) & `rqbit` `9.0`–`9.1.0` Rust uTP vs. `iroh-blobs`](./bittorrent-v2-bep52-and-rqbit-90-to-910-2025-2026-rust-utp-ipv6-remote-dos-fixes-deterministic-merkle-infohashes-vs-iroh-blobs-for-id-fleet-and-nix-2026.md)
- [AWS `s2n-quic` `1.93` Kani Harnesses vs. `quinn-rs` & Cloudflare `quiche`](./aws-s2n-quic-193-kani-harnesses-vs-quinn-rs-and-cloudflare-quiche-for-id-and-fleet-2026.md)
- [IETF QUIC Multipath (`RFC 10069`) & Rust QUIC Implementations (2026)](./draft-ietf-quic-multipath-rfc-10069-and-rust-quic-implementations-2026.md)
- [Holochain `0.6`–`0.7` & Kitsune2 `tx5` WebRTC-to-Iroh Migration](./holochain-06-to-07-and-kitsune2-2025-2026-tx5-webrtc-to-iroh-migration-agent-centric-dht-wasm-zomes-wind-tunnel-and-cal-10-license-vs-iroh-and-willow-for-id-2026.md)
- [Freenet `1.0` & `freenet-core` `v0.2.178` (Dec 2026) vs. Iroh & Willow](./freenet-10-and-freenet-core-v02178-dec-2026-wasmtime-contracts-delegates-plumtree-pq-quic-and-small-world-routing-vs-iroh-and-willow-for-id-and-launchpad-2026.md)
- [Delta Chat `v2` Chatmail Relays & WebXDC over Iroh (2026)](./delta-chat-v2-248-to-2691-chatmail-relays-and-webxdc-sandboxed-p2p-mini-apps-over-iroh-2026.md)

## 7. Primary Sources

- Holepunch / Pear Official Docs & Repos — [HyperDHT API & Lifecycle Reference (`v6.37.0`, Dec 2026)](https://docs.pears.com/p2p/reference/building-blocks/hyperdht/), [`holepunchto/hyperdht` (`MIT`)](https://github.com/holepunchto/hyperdht), [`holepunchto/hyperswarm` (`MIT`)](https://github.com/holepunchto/hyperswarm), [`holepunchto/libudx` (`Apache-2.0`)](https://github.com/holepunchto/libudx), [`holepunchto/udx-native` (`Apache-2.0`)](https://github.com/holepunchto/udx-native), [`holepunchto/blind-pairing`](https://github.com/holepunchto/blind-pairing), and [`holepunchto/protomux-rpc-client`](https://github.com/holepunchto/protomux-rpc-client).
- Rust & Protocol Documentation — [`libudx` `1.7.3` Crate README on Docs.rs](https://docs.rs/crate/libudx/latest/source/README.md), [Discord-Linux P2P & NAT Hole-Punching Guide](https://discord-linux.com/docs/p2p/), [Discord-Linux Holepunch Stack Overview](https://discord-linux.com/docs/p2p/stack), [OpenHaven Hyperswarm Protocol Profile (Jul 2026)](https://openhaven.net/protocols/hyperswarm/), and [Network World — Holepunch / Tether Stack Overview (Mar 2026)](https://www.networkworld.com/article/4151294/an-unstoppable-web-is-a-reality-that-tether-is-orchestrating.html).
