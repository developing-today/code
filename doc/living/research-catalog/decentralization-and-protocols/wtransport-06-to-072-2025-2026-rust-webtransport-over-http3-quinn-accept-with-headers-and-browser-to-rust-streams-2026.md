# `wtransport` (`0.6.1`–`0.7.2`, 2025–2026): Pure-Rust WebTransport over HTTP/3 & Quinn, Custom Handshake Headers, and Browser-to-Rust Real-Time Streams

- **Tier**: `r2` (Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2, Batch 048)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Related Starter (`r1`)**: [`wtransport` Browser-to-Rust HTTP/3 Streams and Datagrams for `id`](./starter-wtransport-browser-to-rust-http3-streams-and-datagrams-for-id-2026.md)
- **Related Catalog Entries**:
  - [Quinn QUIC Proto Transport for Iroh and HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
  - [Cloudflare Quiche 0.30.2 vs. Quinn for `id` and Cloudflare Edge](./cloudflare-quiche-0302-vs-quinn-rs-for-id-and-cloudflare-edge-starter.md)
  - [Iroh 1.0 Wire/API Stability, QNT NAT Traversal, and Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)

## Executive Summary

**`wtransport`** (`BiagioFesta/wtransport`, MIT/Apache-2.0, ~9K SLoC, ~230K monthly downloads across 78 dependent crates including Bytecode Alliance's `wrpc`) is the leading pure-Rust async implementation of **WebTransport over HTTP/3**, built directly on top of **`quinn` (`0.11`)** and **`rustls` (`0.23`)** ([Lib.rs — wtransport](https://lib.rs/crates/wtransport); [Bytecode Alliance `wrpc` Releases](https://github.com/bytecodealliance/wrpc/releases)). Between `0.6.1` (March 2025) and **`0.7.2`** (August 11, 2026), `wtransport` hardened production server ergonomics — adding QUIC connection multiplexing (`accept_from_connection`), custom HTTP/3 session response headers (`accept_with_headers`), and fixing critical connection-teardown panics and reachable assertions ([BiagioFesta/wtransport Releases](https://github.com/BiagioFesta/wtransport/releases); [PQCrypta/wtransport-patched](https://github.com/PQCrypta/wtransport-patched)).

## Release Progression (`0.6.1` → `0.7.2`)

| Version     | Date         | Key Engineering Changes                                                                                                                                                                                                                                                                                                                   |
| :---------- | :----------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`0.6.1`** | `2025-03-21` | Session termination handling (`#239`), `with_bind_socket` builder fix (`#249`), non-blocking `connect_stream` finish fix (`#253`)                                                                                                                                                                                                         |
| **`0.7.0`** | `2026-02-08` | **`accept_from_connection`** (`#292`) to accept WebTransport sessions from an existing QUIC connection; `rcgen` `0.14.5` & TLS backend feature forwarding (`#279`/`#282`); `rustls-pemfile` migration; datagram receive logs moved from `debug` to `trace` (`#296`); `cargo-check-external-types` & lifetime lint cleanup (`#283`–`#286`) |
| **`0.7.1`** | `2026-04-26` | **`accept_with_headers` on `SessionRequest`** (`#304`) for custom auth/protocol HTTP/3 response headers; **upstream fix for `close_reason()` race panic** (`#297`, preventing `"QUIC connection is still alive on close-cast"` panics); `x509-parser` `0.18.1` & `sha2` `0.11.0`                                                          |
| **`0.7.2`** | `2026-08-11` | Fixed reachable assertion bug (`#317` / `#318`)                                                                                                                                                                                                                                                                                           |

_Sources: [BiagioFesta/wtransport Releases](https://github.com/BiagioFesta/wtransport/releases), [PQCrypta/wtransport-patched](https://github.com/PQCrypta/wtransport-patched)._

## Architecture, Trade-Offs & Spec Maturity

1. **Browser-Native QUIC Without WebRTC Signaling Overhead**:
   - Browsers can open a WebTransport session with `new WebTransport('https://host:4433')`, gaining multiplexed bidirectional/unidirectional QUIC streams (zero head-of-line blocking) and unreliable QUIC datagrams (ideal for live cursor/presence/game state) under standard TLS and same-origin security ([Lib.rs — wtransport](https://lib.rs/crates/wtransport)).
   - For local dev and self-signed nodes (such as homelab/LAN `id` peers), `wtransport` supports `with_server_certificate_hashes` (14-day ECDSA certs pinned via SHA-256 hash in browser `serverCertificateHashes`).
2. **Draft Specification Risk (IETF WebTransport Draft-17)**:
   - WebTransport over HTTP/3 is still moving through IETF draft revisions (e.g., Draft-17 `GOAWAY` session draining and `WT_DATA_BLOCKED` flow-control credit signaling tracked by late-2026 implementations such as [`pywebtransport`](https://github.com/lemonsterfy/pywebtransport/blob/main/CHANGELOG.md)). `wtransport` explicitly cautions that wire and API details may shift until final RFC publication.
3. **Comparison Against `iroh`, `quinn`, and Cloudflare `quiche`**:
   - **Direct `quinn` / `iroh`**: Best for native-to-native P2P with NAT hole-punching (QNT), custom ALPNs, and BLAKE3 blob sync ([Iroh 1.0](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md); [Quinn](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)), but browsers cannot open raw UDP/QUIC sockets directly.
   - **`wtransport` (`0.7.2`)**: Bridges browsers directly to Rust servers/relays over HTTP/3 using the same `quinn` + `rustls` stack `iroh` already depends on — minimizing duplicate crypto/QUIC crates in workspace builds.
   - **Cloudflare Edge (`quiche` / WebSockets)**: Cloudflare Workers terminate HTTP/3 at the edge, while direct WebTransport proxying to arbitrary origins has stricter edge constraints than WebSockets; use `wtransport` on direct-QUIC `fleet`/`id` relays and keep WebSocket fallback for corporate UDP-blocked networks.

## Concrete Relevance to `id`, `fleet`, and `roc-arcade-program`

- **Browser-to-Rust `id` & Arcade Gateway**: Pair `wtransport 0.7.2+` (using `accept_with_headers` for session capability tokens and `accept_from_connection` to share a `quinn` endpoint) with a WebSocket fallback so browser clients get unreliable QUIC datagrams for real-time arcade/presence frames and reliable streams for CRDT/blob sync.
- **Pin `>= 0.7.2`**: Always require `0.7.2` or newer to avoid both the `#297` `close_reason()` teardown panic fixed in `0.7.1` and the `#317` reachable assertion fixed in `0.7.2`.

## Primary Sources

- [BiagioFesta/wtransport — GitHub Releases](https://github.com/BiagioFesta/wtransport/releases)
- [WTransport — Lib.rs Crate Overview](https://lib.rs/crates/wtransport)
- [PQCrypta/wtransport-patched — Upstream `#297` Race Fix Notes](https://github.com/PQCrypta/wtransport-patched)
- [Bytecode Alliance `wrpc` Releases (`wtransport` adoption)](https://github.com/bytecodealliance/wrpc/releases)
- [`pywebtransport` Changelog (IETF WebTransport Draft-17 reference)](https://github.com/lemonsterfy/pywebtransport/blob/main/CHANGELOG.md)
