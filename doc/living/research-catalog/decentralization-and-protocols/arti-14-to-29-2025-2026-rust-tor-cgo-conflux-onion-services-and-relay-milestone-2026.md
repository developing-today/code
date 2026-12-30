# Arti 1.4.6–2.9.0 (2025–Dec 2026): Tor Project's Rust Rewrite, Counter Galois Onion (CGO), Conflux, Onion Services & Relay Milestone

- **Slug**: `arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2`
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Parent Epic**: `Refs #20785`
- **Related Catalog Items**:
  - [Arti 2.9 Onion Services & CGO vs Veilid Private Routes and Iroh Relays for `id` (Starter)](./arti-29-onion-services-and-cgo-vs-veilid-and-iroh-relays-for-id-starter.md)
  - [Veilid 0.5–0.6 Rust Onion-Routed P2P & Private Routes](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)
  - [Yggdrasil 0.5.15 Ironwood IPv6 Mesh & Security Hardening](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)

## 1. Architecture & 2025–2026 Milestones (`1.4.6` -> `2.9.0`)

**Arti** (`torproject/arti`, MIT/Apache-2.0) is the Tor Project's ground-up **Rust** implementation designed to replace the legacy C `tor` daemon with a memory-safe, modular, embeddable library and relay stack ([Tor Project Sitemap](https://blog.torproject.org/sitemap/), [December 2025 Tor News](https://newsletter.torproject.org/archive/2025-12-05-december-2025-tor-news/text/)).

- **Counter Galois Onion (CGO)**: Modernizes Tor's legacy AES-CTR (`tor1`) relay cryptography with an authenticated, wide-block-inspired scheme that **prevents active cell tampering**, adds **forward secrecy**, and closes tagging attacks ([December 2025 Tor News](https://newsletter.torproject.org/archive/2025-12-05-december-2025-tor-news/text/)).
- **Conflux & Hidden Service Resilience (`1.4.6`–`1.8.0`, 2025)**: Progressed **Conflux** multipath traffic splitting across multiple circuits for higher throughput, hardened Onion Services v3 resilience, and added usage-based timeouts for strongly isolated circuits in `1.8.0` (Dec 2025), backed by an external **7aSecurity code audit** completed December 18, 2025 ([Tor Project Sitemap](https://blog.torproject.org/sitemap/), [December 2025 Tor News](https://newsletter.torproject.org/archive/2025-12-05-december-2025-tor-news/text/)).
- **`2.0.0` -> `2.9.0` Relay, Directory Authority & RPC Series (Feb–Dec 2026)**:
  - **`Arti 2.0.0`** (Feb 2, 2026) inaugurated the relay, directory authority, and **RPC subsystem** development series (following `1.9.0` proxy improvements in Jan 2026), continuing through **`Arti 2.3.0`** (May 2026), relay bandwidth rate-limit configuration (Oct 2026), and **`Arti 2.9.0`** (released December 1, 2026) ([Tor Project Sitemap](https://blog.torproject.org/sitemap/), [Mix Networks Tracker](https://ungovernable.tech/kb/mix-networks-tracker/), [Arti Git Log](https://git.jordan.im/arti/log.html), [Tor Blog — Arti 2.9.0](https://blog.torproject.org/arti_1_2_6_released/)).

## 2. Design Trade-offs & Failure Modes

- **Latency vs. Anonymity**: Three-hop onion routing (and six-hop Onion Service rendezvous) adds hundreds of milliseconds of RTT—unsuitable for real-time 60 Hz gaming or low-latency CRDT typing, but unmatched for metadata-resistant rendezvous and censorship-resistant transport when backed by Tor's 4M+-user global anonymity set.
- **Relay / Directory Maturity**: While Arti's Rust **client** and Onion Services have matured rapidly and passed external audit (7aSecurity, Dec 2025), full production relay and directory-authority parity with C Tor has been the active focus across the `2.0`–`2.9` cycle in 2026.
- **Circuit Isolation & Memory Overhead**: Aggressive stream isolation improves unlinkability at the cost of extra circuit builds and handshake CPU; `1.8.0`'s usage-based timeouts help bound stale isolated-circuit resource retention.

## 3. Cross-Platform, Wasm & Android Implications

- **Embeddable Rust (`arti-client`) & Android**: Unlike C Tor (which historically forced Android apps to spawn and IPC with a separate daemon binary), Arti's modular Rust crates embed directly into Rust/Android JNI apps without C/OpenSSL fragility, exposing clean async APIs and an official RPC subsystem.
- **Wasm**: Browser Wasm cannot open raw TCP sockets to Tor guard relays directly; browser-side usage requires a WebSocket/WebTunnel or native host bridge.

## 4. Concrete Relevance to Our Projects (`id`, `Fleet`, Homelab)

- **Metadata-Resistant `id` Control Plane & Homelab Rescue**: Embedding `arti-client` (`2.9+`) inside `id` or homelab admin tools enables zero-port-forward, metadata-resistant `.onion` endpoints for high-sensitivity sync or out-of-band SSH/admin access, complementing **Iroh** (high-throughput direct QUIC) and **Veilid** (DHT-native private routes).
- **CGO & Circuit-Isolation Lessons**: Arti's CGO tamper-resistance and usage-based isolated-circuit expiry offer concrete design benchmarks when hardening multi-hop or relayed transports in `id`.

## 5. Primary Citations & Links

1. [Tor Project Blog Sitemap (`Arti 1.4.6`, `1.9.0`, `2.0.0`, 7aSecurity Audit)](https://blog.torproject.org/sitemap/)
2. [December 2025 Tor News (`Arti 1.8.0` & Counter Galois Onion CGO)](https://newsletter.torproject.org/archive/2025-12-05-december-2025-tor-news/text/)
3. [Tor Project Blog (`Arti 2.9.0 released`, Dec 1, 2026)](https://blog.torproject.org/arti_1_2_6_released/)
4. [Arti Rust Implementation Git Log (Oct 2026 Relay Rate Limits)](https://git.jordan.im/arti/log.html)
5. [Mix Networks Research & Deployment Tracker (`Arti 2.3.0` & CGO, Oct 2026)](https://ungovernable.tech/kb/mix-networks-tracker/)
