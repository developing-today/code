# Multi-Transport Carriers & Asymmetric Routing

- **Status:** `Deep Research Complete`
- **Category:** `topic-concept`
- **Lane:** `lane-2` (`decentralization-protocols`)
- **Tracking Issue(s):** `#20785`, `#13926`, `#13929`, `#28444`, `#28664`
- **Related Entries:** [`../software-tools/iroh.md`](../software-tools/iroh.md), [`../crosscutting/offline-sync-revalidation.md`](../crosscutting/offline-sync-revalidation.md), [`../protocols-standards/webtransport-webrtc.md`](../protocols-standards/webtransport-webrtc.md), [`../protocols-standards/ietf-moq-media-over-quic.md`](../protocols-standards/ietf-moq-media-over-quic.md), [`../protocols-standards/p2panda-local-first-sync-stack.md`](../protocols-standards/p2panda-local-first-sync-stack.md), [`../protocols-standards/dtn-bundle-protocol-rfc9171-sneakernet.md`](../protocols-standards/dtn-bundle-protocol-rfc9171-sneakernet.md)
- **Last Updated:** `2026-12-23`
- **Last Researched:** `2026-12-20`
- **Next Refresh:** `2027-03-20`

## 1. Overview & Motivation

**Multi-transport reach** treats every physical or overlay network protocol—QUIC/Iroh, WebTransport (HTTP/3), WebRTC Data Channels, TLS WebSockets, HTTP/2 SSE/POST, NATS Leaf Nodes, Bluetooth/NFC, LoRa, email, and USB sneakernet—as a pluggable **Carrier Adapter** declaring its capability vector (latency class, bandwidth, MTU, symmetry, reliability, NAT traversal, and cryptographic trust guarantees). Applications negotiate the highest-capability carrier available and degrade gracefully across asymmetric or intermittent links without rewriting sync logic.

## 2. Standards, Mechanics & Routing Architecture

### Concurrent Connection Setup: Happy Eyeballs v2 & v3

- **RFC 8305 (Happy Eyeballs v2):** Interleaves IPv6 and IPv4 connection attempts with a short stagger delay (`~250 ms`) so broken IPv6 paths never stall clients.
- **Happy Eyeballs v3 (`draft-ietf-happy-happyeyeballs-v3`, Nov 2026):** Extends concurrent setup across **application protocols and SVCB/HTTPS DNS records** using a 3-level grouping/sorting pipeline (application protocol & security requirements first, then address family), treating unsigned SVCB records as opportunistic while honoring DNSSEC/DoH/DoT-protected records and dynamic DNS updates (`RFC 8765`) ([Happy Eyeballs v3 Draft](https://datatracker.ietf.org/doc/draft-ietf-happy-happyeyeballs-v3/)).
- **Application to Carrier Racing:** Run a bounded race ladder: (1) Direct QUIC / Iroh or WebTransport (`0 ms` start), (2) TLS WebSocket / HTTP/2 (`250 ms` stagger if UDP 443 is blackholed), (3) Store-and-forward bundle queue (DTN / offline OPFS/SQLite) if all live carriers fail.

### Store-and-Forward & Asymmetric Links (DTN RFC 9171 / 9172)

- **Bundle Protocol v7 (`RFC 9171`) & BPSec (`RFC 9172`):** Formalizes custody-based store-and-forward over heterogeneous **Convergence-Layer Adapters (CLAs)** (`RFC 9174` TCPCLv4, UDP, BLE, LoRa, sneakernet) with end-to-end block integrity/confidentiality independent of hop-by-hop TLS ([IETF Architecture / RFC 9171 & 9172](https://www.ietf.org/archive/id/draft-many-tiptop-ip-architecture-01.html)).
- **Asymmetric Routing as First-Class:** Downlink and uplink do not need to share the same carrier—for example, high-bandwidth downlink via Cloudflare R2/CDN or MoQ relay paired with low-bandwidth uplink via HTTP POST, LoRa packet, or batched reconnect sync.

### Carrier Capability Contract Matrix

| Carrier                     | Symmetry                       | Unreliable Datagrams      | Typical Safe Payload MTU | Browser Native          | Survives UDP-443 Block       |
| --------------------------- | ------------------------------ | ------------------------- | ------------------------ | ----------------------- | ---------------------------- |
| **Iroh QUIC (Native)**      | Bidirectional P2P + DERP relay | Yes (QUIC datagrams)      | `~1,150 B`               | No (needs bridge)       | Yes (via HTTPS/DERP relay)   |
| **WebTransport (HTTP/3)**   | Client -> Server               | Yes (RFC 9221)            | `~1,150 B`               | Yes (Baseline Mar 2026) | No -> fall back to WS/MASQUE |
| **WebRTC Data Channels**    | Bidirectional P2P + TURN       | Yes (`maxRetransmits: 0`) | `~1,200 B`               | Yes (Universal)         | Yes (via TURN-TLS 443)       |
| **TLS WebSocket / HTTP/2**  | Bidirectional / Request-Reply  | No (TCP HoL blocking)     | Stream / chunked         | Yes (Universal)         | Yes (TCP 443)                |
| **DTN Bundle / Sneakernet** | Asymmetric / Unidirectional    | No (immutable bundles)    | Arbitrary (chunked)      | Via File/OPFS/QR        | Yes (fully air-gapped)       |

## 3. Failure Modes & Fault-Injection Testing

1. **Silent UDP Blackholing (Hotel / Corporate Wi-Fi):** Packets drop with zero ICMP unreachable; without a strict Happy Eyeballs stagger timer (`250–400 ms`), WebTransport/QUIC stalls for 5–15 seconds before fallback.
2. **Carrier Flap & Duplicate Delivery:** Rapid switching between Wi-Fi and LTE (or parallel carrier racing) delivers duplicate frames out of order. Every upper-layer protocol (CRDT ops, `id.run/v1` chunks, NATS/p2panda logs) **must** be idempotent and content-addressed (BLAKE3 / operation hash).
3. **MTU Mismatch & Path Blackhole:** Oversized datagrams silently vanish on PPPoE/VPN/cellular paths; clamp unreliable datagrams to `<= 1,150 B` and fall back to reliable streams for larger payloads.
4. **Testing Blind Spot:** Browser "Offline" toggles do not exercise partial UDP drops, asymmetric latency, or service-worker bypasses (`#28175`). Validate the fallback matrix with synthetic fault injection (`tc netem`, proxy UDP-443 drop rules, and origin-socket disconnects).

## 4. Concrete Relevance to `developing-today/code`

- **Epic `#13926` & Adapter Contract `#13929` (`multi-transport-reach-*`):** Implemented security-tier and asymmetric-routing core in [`pkgs/id/crates/id-worlds/src/multi_transport.rs`](../../../../pkgs/id/crates/id-worlds/src/multi_transport.rs): `CarrierKind` (`Gopher`, `Telnet`, `SneakernetBundle`, `GeminiTls`, `Https`, `Ssh`, `IrohQuic`) with monotonic `security_tier() -> u8` (`0` plaintext, `1` signed offline bundle, `2` TLS/TOFU, `3` mutually authenticated E2E) and `supports_writes() -> bool`; `AsymmetricRoutePolicy` (`min_carrier`, `read_carrier`, `write_carrier`, `validate()`, `authorize_write()`); `StoreAndForwardEnvelope` + `verify_store_and_forward_receipt` (enforcing receipt-time capability revocation); `WorldJoinPolicy` + `JoinAccess::{Full, ReadOnly}` (`#18621`); `TransportError::{CarrierDowngrade, ReadOnlyCarrier, CapabilityRevoked}`; and `ExternalChatProxyAdapter`. A future capability-vector `Carrier` trait (e.g., `latency_tier`, `max_datagram_bytes`, `is_symmetric`, `supports_p2p`, `requires_online`) and Happy Eyeballs v3-style staggered fallback across WebTransport/WebRTC remain design targets rather than checked-in Rust symbols.
- **ROC Arcade Spec 3/3 (`#28444`):** Enables spanning microcontroller/LoRa -> mobile PWA -> desktop -> datacenter tiers over a single idempotent, content-addressed message envelope.

## 5. Primary Citations & Links

- IETF `draft-ietf-happy-happyeyeballs-v3` (Happy Eyeballs Version 3, Nov 2026): https://datatracker.ietf.org/doc/draft-ietf-happy-happyeyeballs-v3/
- IETF DTN Architecture referencing RFC 9171 (BPv7) & RFC 9172 (BPSec): https://www.ietf.org/archive/id/draft-many-tiptop-ip-architecture-01.html

## Living Roc Host ABI Cross-Reference

Multi-transport world carriers and ROC Arcade envelopes under `pkgs/id/` run over host platforms implementing the living Roc host ABI contracts audited at `3394db6db86b`:

- **World sandbox (`roc-world`):** [`pkgs/id/examples/roc-world/ABI.md`](../../../../pkgs/id/examples/roc-world/ABI.md) (16 `plaza_*` Wasm exports + linear `memory` + optional Roc Wasm32 linker stack globals trio `__stack_pointer`/`__stack_low`/`__stack_high`; `plaza_abi_version() -> 1`, `plaza_compiler_dialect_version() -> 1` for `roc-v1`, `plaza_state_codec_version() -> 1` for `utf8-text-v1`; 8 `roc_*` callbacks in `platform.roc`), matching [`pkgs/id/crates/id-worlds/src/sandbox.rs`](../../../../pkgs/id/crates/id-worlds/src/sandbox.rs).
- **Browser Wasm (`roc-web-wasm`):** [`pkgs/id/examples/roc-web-wasm/ABI.md`](../../../../pkgs/id/examples/roc-web-wasm/ABI.md) (14 `web_*` Wasm exports + linear `memory`; `web_abi_version() -> 1`; 8 `roc_*` callbacks in `platform.roc`).
- **Stdio host (`roc-stdio`):** [`pkgs/id/examples/roc-stdio/platform.roc`](../../../../pkgs/id/examples/roc-stdio/platform.roc) (3 `roc_*` callbacks: `roc_init`, `roc_update`, `roc_view`).
