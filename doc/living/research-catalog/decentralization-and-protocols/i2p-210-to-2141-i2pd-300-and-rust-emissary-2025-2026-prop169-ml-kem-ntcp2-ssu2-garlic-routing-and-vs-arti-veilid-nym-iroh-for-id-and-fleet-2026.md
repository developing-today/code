# I2P `2.10`–`2.14.1`, `i2pd` `3.0.0`, and Pure-Rust `emissary` (2025–2026): Proposal 169 ML-KEM Hybrid Ratchet, `NTCP2-PQ` / `SSU2-PQ`, Unidirectional Garlic Routing, and Comparison vs. Arti, Veilid, Nym, and Iroh for `id` and `Fleet` (2026)

- **Lane**: Research Library Lane 2 — Decentralization & Protocols (`lane2-b174`)
- **Last verified**: 2026-12-29
- **Tracking**: `Refs #20785`
- **Primary targets**: `id`, `Fleet`, `Launchpad`, Talos/Kubernetes Homelab
- **Related catalog notes**:
  - [Arti `1.4`–`2.9` (2025–2026): Rust Tor, CGO, Conflux, Onion Services, and Relay Milestone](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md)
  - [Veilid `0.5`–`0.6` (2025–2026): Rust Onion-Routed P2P, Private Routes, DHT, `VLD1` ML-DSA, and Iroh Hybrid](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)
  - [Nym Mixnet (2025–2026): Rust 5-Hop Sphinx, SURBs, zk-nyms, `nym-sdk`, and vs. Arti/Veilid/GotaTun DAITA](./nym-mixnet-2025-2026-rust-5hop-sphinx-surbs-zk-nyms-nym-sdk-1216-smolmix-nym-bridges-and-amneziawg-dvpn-vs-arti-veilid-and-gotatun-daita-for-id-and-fleet-2026.md)
  - [Noise Protocol (`snow` Rust) and PQNoise ML-KEM (2026)](./noise-protocol-snow-rust-and-pqnoise-ml-kem-2026.md)
  - [Iroh `1.5`–`1.7`: Post-Quantum `X25519MLKEM768`, Relay v3, and `noq` Hardening (2026)](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
  - [Yggdrasil `0.5.15`: Ironwood IPv6 Mesh Routing, QUIC SNI, and Security Hardening (2026)](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)

## Executive Summary

Between **September 2025 and November 2026**, **I2P (The Invisible Internet Project)** completed one of the fastest end-to-end post-quantum cryptographic transitions of any production P2P anonymity overlay while diversifying beyond its legacy Java router:

- **End-to-End & Transport Post-Quantum Rollout (Proposal 169, FIPS 203 ML-KEM + X25519)**: Across **Java I2P `2.10.0` (Sep 2025) → `2.11.0` (Feb 9, 2026) → `2.12.0` (Apr 20, 2026) → `2.13.0` (Jul 20, 2026) → `2.14.0` (Oct 20, 2026, API `0.9.71`) → `2.14.1` (Nov 4, 2026)**, I2P shipped hybrid ML-KEM-512/768/1024 + X25519 across the end-to-end `ECIES-X25519-AEAD-Ratchet` (default-on in `2.11.0`), TCP transport **`NTCP2-PQ`** (`2.12.0`, handshake fixes in `2.14.1`), and UDP transport **`SSU2-PQ`** (`2.13.0`), while completely removing legacy `SSU1` code ([I2P Roadmap](https://i2p.net/en/get-involved/roadmap/); [I2P `2.13.0` Release](https://i2p.net/en/blog/2026/07/20/i2p-2.13.0-release/); [Prop 169 Spec](https://i2p.net/en/proposals/169-pq-crypto/)).
- **Multi-Language Router Diversity (`i2pd 3.0.0` & Rust `emissary`)**: C++ **`i2pd 3.0.0`** shipped **October 20, 2026** alongside Java I2P `2.14.0` with configurable `ntcp2.version` `3`–`5` (`ML-KEM-512/768/1024`, defaulting to `4` / `ML-KEM-768` on PQ builds; [`PurpleI2P/i2pd` Releases](https://github.com/PurpleI2P/i2pd/releases); [Safeguard.sh Technical Deep Dive, Oct 26, 2026](https://safeguard.sh/resources/blog/i2p-explained-garlic-routing-tunnels-the-network-database-floodfills-and-how-it-differs-from-tor)). Simultaneously, **`emissary`** (`altonen/emissary` / `eepnet/emissary`), a lightweight embeddable **Rust** I2P router (`emissary-core` async library + `emissary-cli` on Tokio) supporting `NTCP2`, `SSU2`, `I2CP`, `SAMv3`, HTTP, and SOCKSv5, emerged as the first viable Rust embedding path for I2P ([`altonen/emissary` GitHub](https://github.com/altonen/emissary); [I2P Blog — New I2P Routers, Oct 16, 2025](https://i2p.net/en/blog/)).
- **Threat-Model & Operational Reality**: I2P is a packet-switched, **unidirectional garlic-routed** P2P overlay designed for internal hidden-to-hidden communication rather than clearnet exit proxying. It explicitly **does not hide** that a host runs I2P, experienced **DoS and resource-exhaustion instability in February 2026** ("Stormy Weather", Feb 4, 2026), and responded with Sybil mitigations (`2.11.0`), per-tunnel bandwidth limits (Prop 168, `2.13.0`), and constant-time AES/EdDSA hardening (`2.13.0`–`2.14.0`).

## 1. Architecture: Unidirectional Garlic Routing, Daily-Rotating `netDb`, and Transports

### Unidirectional Tunnels & Garlic Bundling

- **Four-tunnel round trip**: Unlike Tor's bidirectional circuits, every I2P endpoint builds separate **outbound** and **inbound** unidirectional tunnels (default lifetime: **`10 minutes`**). A request and its reply traverse **four distinct tunnels** (Alice outbound → Bob inbound; Bob outbound → Alice inbound), preventing any single hop from observing both directions of a flow ([Safeguard.sh I2P Analysis](https://safeguard.sh/resources/blog/i2p-explained-garlic-routing-tunnels-the-network-database-floodfills-and-how-it-differs-from-tor)).
- **Garlic cloves**: Multiple messages ("cloves"—e.g., application data, LeaseSet updates, and delivery status receipts) are bundled inside a single layered encrypted "bulb" to obscure message boundaries and reduce delivery-confirmation correlation.
- **Daily-rotating Kademlia `netDb` (Floodfills)**: Routers bootstrap from signed `i2pseeds.su3` bundles fetched over HTTPS reseed servers, then store/query `RouterInfo` and `LeaseSet2` records across floodfill routers. Search keys are hashed with the current UTC date (`YYYYMMDD`), rotating completely at `00:00 UTC` daily so no static floodfill set can permanently eclipse a target key.

### Transport Layer: `NTCP2` (TCP) vs. `SSU2` (UDP)

Both modern transports are built on the **Noise Protocol Framework** (replacing I2P's 2003 ElGamal/NTCP1/SSU1 stack; `SSU1` was disabled in Dec 2023 and its code completely removed in `2.13.0`):

| Dimension                           | `NTCP2` (TCP, Noise-based)                                                                                                                                      | `SSU2` (UDP, Noise-based)                                                               |
| ----------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| **Probing Resistance**              | Random delay + random reads after AEAD authentication failure                                                                                                   | Drops invalid packets silently, or sends Retry unidentifiable without `netDb` intro key |
| **NAT Traversal & Mobility**        | None (direct TCP)                                                                                                                                               | Built-in NAT traversal relays, peer testing, and connection migration                   |
| **Post-Quantum Rollout (Prop 169)** | **`NTCP2-PQ`** shipped in Java I2P `2.12.0` (Apr 2026); handshake fixes in `2.14.1` (Nov 2026); `i2pd 3.0.0` (`ntcp2.version=3..5`, default `4` = `ML-KEM-768`) | **`SSU2-PQ`** shipped in Java I2P `2.13.0` (Jul 2026); token & peer-test improvements   |

### Proposal 169: Hybrid `ECIES-X25519-AEAD-Ratchet` + FIPS 203 `ML-KEM`

Because ML-KEM provides ephemeral encapsulation only and cannot directly substitute for static-key Diffie-Hellman in Noise `IK` handshakes, I2P's **PQ Hybrid ECIES-X25519-AEAD-Ratchet** pairs **X25519** with **FIPS 203 ML-KEM-512, ML-KEM-768, or ML-KEM-1024** plus **FIPS 202 SHA3-128/256 & SHAKE128/256** ([PQ Hybrid ECIES Spec, API `0.9.69`](https://i2p.net/en/docs/specs/ecies-hybrid/)):

- Uses the Noise-Hybrid `ekem1` pattern (`ENCAPS(encap_key) -> (ciphertext, kem_shared_key)` mixed into the Noise symmetric state via `MixHash` + `MixKey`, always yielding a 32-byte `kem_shared_key`).
- Expands New Session (`NS`) and New Session Reply (`NSR`) messages from two to **three ChaCha20-Poly1305 sections**: Section 1 carries the encrypted PQ encapsulation key (`NS`) or PQ ciphertext (`NSR`), Section 2 carries the static key (`NS`) or empty payload (`NSR`), and Section 3 carries the application payload.
- Targets **"harvest now, decrypt later"** adversaries recording encrypted link and end-to-end traffic today.

## 2. 2025–2026 Release Cadence & Failure Modes

| Date              | Release                                         | Verified Key Changes                                                                                                                                                                                                                                                       |
| ----------------- | ----------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Sep 8, 2025**   | Java I2P `2.10.0`                               | Initial PQ crypto testing (opt-in/off by default); I2PSnark UDP trackers; Hidden Mode stability ([I2P `2.10.0`](https://i2p.net/en/blog/2025/09/08/i2p-2.10.0-release/)).                                                                                                  |
| **Oct 16, 2025**  | Ecosystem                                       | I2P blog formally spotlights **`emissary`** (Rust) and **`go-i2p`** (Go) embeddable routers ([I2P Blog](https://i2p.net/en/blog/)).                                                                                                                                        |
| **Feb 4–9, 2026** | Network Event + `2.11.0`                        | _"Stormy Weather"_ ongoing DoS/resource-exhaustion attacks; `2.11.0` ships **Sybil mitigations**, **Hybrid PQ ML-KEM Ratchet default-on**, Jetty 12 / Java 17+ floor, and SAM Datagram 2/3 ([I2P Roadmap](https://i2p.net/en/get-involved/roadmap/)).                      |
| **Apr 20, 2026**  | Java I2P `2.12.0`                               | **`NTCP2-PQ`** transport (Prop 169); NetDB lookup fixes with ElGamal disabled ([I2P `2.12.0`](https://i2p.net/en/blog/2026/04/20/i2p-2.12.0-release/)).                                                                                                                    |
| **Jul 20, 2026**  | Java I2P `2.13.0`                               | **`SSU2-PQ`** transport (Prop 169); **SSU1 removed**; **Prop 168 per-tunnel bandwidth limits**; Prop 167 I2CP LS service records; constant-time crypto & audit fixes; BouncyCastle ML-KEM `1.84` ([I2P `2.13.0`](https://i2p.net/en/blog/2026/07/20/i2p-2.13.0-release/)). |
| **Oct 20, 2026**  | Java I2P `2.14.0` (API `0.9.71`) & `i2pd 3.0.0` | Constant-time AES & EdDSA comparison; garlic clove parsing & NTCP2 buffer fixes; SAM Datagram 2/3 subsession fixes; `i2pd 3.0.0` C++ PQ parity.                                                                                                                            |
| **Nov 4, 2026**   | Java I2P `2.14.1`                               | **`NTCP2-PQ` handshake fixes** ([I2P Release Categories](https://i2p.net/en/categories/release/)).                                                                                                                                                                         |

### Failure Modes & Security Boundaries

- **DoS & Sybil vulnerability**: Because every peer participates in routing and floodfill selection is decentralized, I2P remains susceptible to IP-layer flooding, tunnel-build exhaustion, and floodfill Sybil churn—evidenced by the February 2026 _"Stormy Weather"_ incident and motivating Prop 168 per-tunnel throttling.
- **No traffic-analysis / endpoint-hiding guarantee against global adversaries**: I2P does not conceal that a node runs I2P, uses low-latency packet switching (unlike Nym's continuous cover-traffic mixnet), and carries a higher multi-hop latency penalty (4 tunnels per RTT) than direct QUIC/Iroh.
- **Version dual-numbering & embedding friction**: Java I2P requires Java 17+ and tracks separate product (`2.14.0`) vs. spec API (`0.9.71`) numbers; `emissary` is still emerging (`v0.2+` era) and requires verifying PQ (`NTCP2-PQ`/`SSU2-PQ`) parity before production embedding.

## 3. Comparison vs. Arti (Tor), Veilid, Nym, Yggdrasil & Iroh (Late 2026)

| Stack                                        | Routing & Anonymity Model                                       | Rust / Embeddable Status                                      | Post-Quantum Status (Late 2026)                                              | Latency & Throughput Fit                                                                             |
| -------------------------------------------- | --------------------------------------------------------------- | ------------------------------------------------------------- | ---------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- |
| **I2P (`2.14.1` / `i2pd 3.0` / `emissary`)** | Unidirectional 4-tunnel garlic routing + daily-rotating `netDb` | Emerging (`emissary-core` async Rust; Java/`i2pd` C++ mature) | **Strong**: ML-KEM + X25519 hybrid ratchet, `NTCP2-PQ`, `SSU2-PQ` (Prop 169) | Medium-high latency; strong for hidden-to-hidden P2P & torrents; no clearnet exit focus              |
| **Arti (`2.9`, Tor)**                        | Bidirectional 3-hop onion circuits + directory authorities      | **Mature** (`arti-client` Rust; Conflux + onion services)     | Hybrid PQ circuit handshakes evolving                                        | Lower-latency clearnet + `.onion` services; stronger censorship-circumvention (pluggable transports) |
| **Veilid (`0.6`)**                           | 3-hop private routes + Kademlia DHT                             | **Native Rust** (mobile/Android/Wasm-oriented)                | `VLD1` ML-DSA / PQ roadmap                                                   | App-native P2P private routing; smaller anonymity set than Tor/I2P                                   |
| **Nym Mixnet**                               | 5-hop Sphinx mixnet + cover traffic + SURBs                     | **Native Rust** (`nym-sdk`)                                   | Classical Sphinx + PQ roadmap                                                | Highest metadata resistance, highest latency/bandwidth overhead                                      |
| **Iroh (`1.7`)**                             | Direct QUIC hole-punching + stateless HTTP/QUIC relays          | **Native Rust** (`noq`, UniFFI mobile, Wasm)                  | **`X25519MLKEM768`** TLS 1.3 QUIC                                            | Lowest latency, highest throughput; **not** an anonymity network (IPs visible to peers/relays)       |

## 4. Cross-Platform, Wasm, Android & Concrete Relevance to `id` and `Fleet`

1. **Browser/Wasm boundary**: I2P's raw TCP (`NTCP2`) and UDP (`SSU2`) router transports cannot run natively inside browser sandboxes without a WebSocket/WebTransport bridge to a local daemon (`i2pd` / `emissary-cli`). On **Android**, `i2pd` already ships official packages and `emissary-core` is pure-Rust/Tokio-embeddable, though continuous 10-minute tunnel rebuilds and floodfill participation impose noticeable mobile battery/Doze penalties compared to Iroh's on-demand QUIC connections.
2. **Where I2P fits (and does not fit) for `id` and `Fleet`**:
   - **Keep Iroh `1.7` (`X25519MLKEM768`) as the primary `id` / `Fleet` transport**: For interactive sync (`Automerge`/`Willow`/`iroh-blobs`), direct QUIC hole-punching + self-hosted relays beat I2P by an order of magnitude on latency, mobile battery, and NAT traversal.
   - **Track `emissary-core` as an optional high-privacy transport plugin**: For `id` users requiring IP-hiding peer-to-peer sync without a centralized directory authority or Tor exit infrastructure, `emissary-core` (via SAMv3 or direct Rust trait integration) is a cleaner architectural match than shelling out to JVM I2P—**gated** on `emissary` achieving full Prop 169 (`NTCP2-PQ` / `SSU2-PQ`) and Prop 168 per-tunnel throttling parity.
   - **Reuse Prop 169's Noise-Hybrid `ekem1` pattern**: I2P's documented 3-section `NS`/`NSR` ML-KEM + X25519 hybrid ratchet framing is a concrete production reference for any custom Noise-based P2P handshakes in `id` or homelab tunnels.

## References

1. [I2P Development Roadmap — _2026 Releases (`2.11.0`–`2.14.1`, Prop 167/168/169)_](https://i2p.net/en/get-involved/roadmap/)
2. [I2P Specification — _Proposal 169: Post-Quantum Crypto Protocols_](https://i2p.net/en/proposals/169-pq-crypto/)
3. [I2P Specification — _PQ Hybrid `ECIES-X25519-AEAD-Ratchet` (FIPS 203 ML-KEM + FIPS 202 SHA3/SHAKE, API `0.9.69`)_](https://i2p.net/en/docs/specs/ecies-hybrid/)
4. [I2P Blog — _I2P `2.13.0` Release (`SSU2-PQ`, `SSU1` Removal, Per-Tunnel Limits, Constant-Time Crypto, Jul 20, 2026)_](https://i2p.net/en/blog/2026/07/20/i2p-2.13.0-release/)
5. [I2P Blog — _I2P `2.12.0` Release (`NTCP2-PQ`, Apr 20, 2026)_](https://i2p.net/en/blog/2026/04/20/i2p-2.12.0-release/)
6. [I2P Blog — _I2P `2.10.0` Release (PQ Testing, Sep 8, 2025)_](https://i2p.net/en/blog/2025/09/08/i2p-2.10.0-release/)
7. [I2P Blog Archive — _New I2P Routers (`emissary`/`go-i2p`, Oct 16, 2025), Stormy Weather (Feb 4, 2026), and `2.14.1` (Nov 4, 2026)_](https://i2p.net/en/blog/)
8. [GitHub — `altonen/emissary` (_Rust Implementation of the I2P Protocol Stack_)](https://github.com/altonen/emissary)
9. [GitHub — `PurpleI2P/i2pd` Releases (_`i2pd 3.0.0`, C++ I2P Daemon_)](https://github.com/PurpleI2P/i2pd/releases)
10. [Safeguard.sh — _I2P Explained: Garlic Routing, Tunnels, `netDb`, and How It Differs from Tor_ (Oct 26, 2026)](https://safeguard.sh/resources/blog/i2p-explained-garlic-routing-tunnels-the-network-database-floodfills-and-how-it-differs-from-tor)
