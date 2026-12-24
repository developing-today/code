# noq (QUIC Multipath & NAT Traversal) & iroh-blobs Modular P2P Transport (Late 2026 Refresh)

- **Slug**: `noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026`
- **Category**: P2P Networking, QUIC & Content-Addressed Sync
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (refreshed)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [noq QUIC Multipath & QLog Diagnostics for id & Fleet Starter](./noq-quic-multipath-qlog-diagnostics-for-id-and-fleet-starter.md)
  - [iroh 1.0 & iroh-blobs 0.90–1.0 Modular Protocols](./iroh-1-0-and-iroh-blobs-090-to-10-2025-2026-irpc-connection-pool-provider-events-and-modular-protocols-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

In **2026**, number0 completed two structural shifts under the **Iroh** stack: replacing its below-QUIC path-shuffling layer with **`noq`**—a dedicated QUIC implementation forked from Quinn announced on **March 19, 2026** featuring native **QUIC Multipath**, **QUIC-level NAT Traversal**, **QUIC Address Discovery (QAD)**, and extended **QLog** telemetry ([noq Announcement](https://www.iroh.computer/blog/noq-announcement), [n0-computer/iroh](https://github.com/n0-computer/iroh))—and decoupling application protocols (`iroh-blobs`, `iroh-gossip`, `iroh-docs`) out of core `iroh` into standalone crates composed via an ALPN `Router` ([iroh 1.0 Roadmap](https://www.iroh.computer/roadmap), [n0-computer/iroh-blobs](https://github.com/n0-computer/iroh-blobs)).

## 2. Architectural Shifts in `noq` & `iroh-blobs`

### 2.1 `noq` — First-Class QUIC Multipath & NAT Traversal

- **Native QUIC Multipath**: Previously, Iroh hid relay, direct IPv4, and direct IPv6 links beneath Quinn like a mini-NAT, forcing manual congestion-controller reset hacks when switching paths. In `noq`, every link (relay, direct IPv4, direct IPv6) is a **first-class QUIC path** with independent per-path congestion control and systematic path selection ([noq Announcement](https://www.iroh.computer/blog/noq-announcement)).
- **QUIC-Level NAT Traversal**: Expresses UDP hole-punching directly inside QUIC rather than below it, giving the QUIC congestion controller and loss detector full visibility across hundreds of thousands of real-world devices.
- **QUIC Address Discovery (QAD)**: Deployed since Iroh `0.32`, QAD replaces unencrypted STUN with encrypted QUIC address discovery at zero extra RTT—preventing middlebox ossification and improving client IP privacy.
- **Extended Multipath QLog**: Adds broad QLog schema coverage plus custom multipath packet-flow events inspectable in `qvis` and number0's multipath viewer prototype.

### 2.2 Modular `iroh` + `iroh-blobs` Composition

- **Core vs. Protocol Split**: The `n0-computer/iroh` workspace focuses strictly on key-addressed QUIC connectivity (`iroh`, `iroh-relay`, `iroh-base`, `iroh-dns-server` for DNS/Pkarr lookup at `dns.iroh.link`) plus the standalone `iroh doctor` connectivity CLI ([iroh Roadmap](https://www.iroh.computer/roadmap), [n0-computer/iroh](https://github.com/n0-computer/iroh)).
- **BLAKE3 Verified Streaming (`iroh-blobs`)**: Dual-licensed Apache-2.0/MIT, `iroh-blobs` transfers arbitrary-size `Blob`s and 32-byte `Link` sequences (`HashSeq`) over a single QUIC stream using **BLAKE3 verified streaming** (`BlobTicket`, `MemStore`/`FsStore`, `BlobsProtocol`), registered via `Router::builder(endpoint).accept(iroh_blobs::ALPN, blobs)` ([n0-computer/iroh-blobs](https://github.com/n0-computer/iroh-blobs)).

## 3. Trade-Offs, Failure Modes & Production Caveats

- **Draft Spec Churn**: Both QUIC Multipath and QUIC NAT Traversal inside `noq` track evolving IETF drafts; APIs and wire behaviors are still maturing as external users adopt `noq` beyond Iroh ([noq Announcement](https://www.iroh.computer/blog/noq-announcement)).
- **`iroh-blobs` Stability Branching**: The `iroh-blobs` README explicitly flags cutting-edge rewritten branches as non-production until stabilized, directing conservative deployments to pin tested release lines (historically `0.35` vs. newer `0.9x`/`1.0` lines)—making explicit Cargo version pinning and relay compatibility checks essential ([n0-computer/iroh-blobs](https://github.com/n0-computer/iroh-blobs)).

## 4. Cross-Platform, Wasm & Android Implications

- **Mobile & Multi-Homed Devices**: `noq`'s per-path QUIC Multipath state is ideal for Android/iOS devices straddling Wi-Fi and cellular, seamlessly promoting direct UDP paths while keeping the relay path warm as an active backup.
- **Browser / Wasm**: Native Rust nodes speak `noq` over UDP; browser clients still require relay/WebTransport bridging because browsers cannot open raw UDP sockets for hole-punching.

## 5. Concrete Relevance to `developing-today/code` (`id`, `fleet` & Nix)

- **Clean Multipath Telemetry in `id`**: Enabling `noq` QLog traces (behind a debug flag) plus `iroh doctor` diagnostics lets `id` and `fleet` operators visually audit relay-to-direct hole-punching transitions and packet loss without ad-hoc logging.
- **Composable ALPN Router**: Registering `iroh-blobs` alongside custom `id` sync/RPC ALPNs on one `Endpoint` + `Router` avoids duplicate hole-punching and reuses a single QUIC Multipath connection pool across blob transfers and control traffic.

## 6. Verification & Epistemic Notes

- **Verified Facts**: March 19, 2026 `noq` announcement (QUIC Multipath, QUIC NAT Traversal, QAD replacing STUN, extended multipath QLog), `n0-computer/iroh` workspace crate split (`iroh`, `iroh-relay`, `iroh-base`, `iroh-dns-server`, `iroh doctor`), and `n0-computer/iroh-blobs` BLAKE3 verified streaming / ALPN `Router` API are verified directly from `iroh.computer` and official GitHub repositories.
