# `moq-dev/web-transport` Workspace (`web-transport-iroh` `0.9.0`, `web-transport-noq`, `qmux`, and `web-transport-ffi` `0.2.2`) vs. `wtransport` for `id`, `Launchpad`, and `Super` (2026)

- **Slug**: `moq-dev-web-transport-workspace-web-transport-iroh-noq-qmux-and-uniffi-vs-wtransport-for-id-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b074`
- **Status**: `r1` (deep-dive multi-backend transport & FFI architecture audit)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [wtransport 0.6 to 0.7.2 Rust WebTransport over HTTP/3 and Quinn](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
  - [WebTransport HTTP/3 draft-17, Safari 26.4, and MoQT draft-23](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
  - [Cloudflare moq-rs draft-18 vs. moq-dev moq-lite and WebTransport WGLC](./cloudflare-moq-rs-draft18-vs-moq-dev-moq-lite-and-webtransport-wglc-wire-interop-2026.md)
  - [Iroh 1.5 to 1.7 Post-Quantum X25519MLKEM768, Relay v3, and Noq Hardening](./iroh-15-to-17-post-quantum-x25519mlkem768-relay-v3-and-noq-hardening-2026.md)
  - [Noq QUIC and iroh-blobs 1.0 Modular P2P Transport Refresh](./noq-quic-and-iroh-blobs-10-modular-p2p-transport-refresh-2026.md)
  - [Cloudflare quiche 0.26 to 0.30.2 BoringSSL 5 PQ and Zero-Copy Datagrams](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)

## Executive Summary

With IETF **WebTransport over HTTP/3** (`draft-ietf-webtrans-http3-17`, Nov 2, 2026) and the **WebTransport Protocol Framework** (`draft-ietf-webtrans-overview-14`, Nov 2, 2026) in **WG Last Call** ([IETF `webtrans` WG](https://datatracker.ietf.org/wg/webtrans/), [`draft-ietf-webtrans-http3-17`](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http3/)) and Safari/iOS `26.4` joining Chromium and Firefox ([DEV Community MoQ 2026](https://dev.to/masonwritescode/media-over-quic-in-2026-a-hands-on-intro-for-web-devs-ddh)), the central engineering challenge for `developing-today/code` is no longer _whether_ browsers speak WebTransport — it is how to share **one** multiplexed stream/datagram protocol across **Iroh P2P (`noq`)**, **browsers (`web-transport-wasm`)**, **UDP-blocked corporate firewalls (`qmux` over WebSockets)**, **Cloudflare edge (`quiche`)**, and **Android Kotlin (`Launchpad`)**.

The **`moq-dev/web-transport`** monorepo solves this via a trait-abstracted multi-backend workspace (`web-transport-trait`, `web-transport-quinn` `0.14.0`, `web-transport-noq`, `web-transport-quiche`, **`web-transport-iroh` `0.9.0`** published Nov 22, 2026 under dual MIT/Apache-2.0, `web-transport-wasm`, **`qmux` / `@moq/qmux`**, `web-transport-node`, and **`web-transport-ffi` `0.2.2`** UniFFI bindings) ([GitHub `moq-dev/web-transport`](https://github.com/moq-dev/web-transport), [Crates.io `web-transport-iroh 0.9.0`](https://crates.io/crates/web-transport-iroh), [Crates.io `web-transport-ffi 0.2.2`](https://crates.io/crates/web-transport-ffi)). Unlike `wtransport` (which is tightly coupled to Quinn + HTTP/3), `moq-dev/web-transport` lets a single Rust protocol crate run unmodified over **Iroh**, **Noq**, **Quinn**, **Cloudflare `tokio-quiche`**, **browser WebTransport**, and **QMux-over-WebSocket**.

## Architecture & Workspace Decomposition

### 1. Trait Layer & Multi-Backend Crates (`rs/` & `js/`)

- **`web-transport-trait` (Verified)**: Defines async and poll-based traits for sessions, bidirectional/unidirectional streams, and datagrams across both native Rust and `wasm32` targets, isolating application protocols from backend specifics ([GitHub `moq-dev/web-transport`](https://github.com/moq-dev/web-transport)).
- **QUIC / HTTP/3 Backends (Verified)**:
  - `web-transport-quinn` (`0.14.0`): Wraps `quinn` with lazy IPv4 (`0.0.0.0:0`) / IPv6 (`[::]:0`) socket binding and `rustls-platform-verifier` via `ClientBuilder::new().with_system_roots()?` ([Docs.rs `web-transport-quinn 0.14.0`](https://docs.rs/crate/web-transport-quinn/latest)).
  - `web-transport-noq`: Wraps **`noq`** (Number 0's Quinn fork powering Iroh `1.x` multipath and stream affinity) ([GitHub `moq-dev/web-transport`](https://github.com/moq-dev/web-transport)).
  - `web-transport-quiche`: Wraps Cloudflare `quiche` via `tokio-quiche` ([GitHub `moq-dev/web-transport`](https://github.com/moq-dev/web-transport)).
  - **`web-transport-iroh` (`0.9.0`, Nov 22, 2026; `2.1K SLoC`, dual MIT/Apache-2.0, Copyright N0, Inc.)**: Runs WebTransport sessions over `iroh` P2P connections in either **raw QUIC mode** (`QuicRequest`) or **HTTP/3 `CONNECT` mode** (`H3Request`, supporting full `proto::ConnectResponse` headers and structured `ConnectError::ErrorStatus(Box<ConnectResponse>)` rejections) ([Docs.rs `web-transport-iroh`](https://docs.rs/web-transport-iroh), [Crates.io `web-transport-iroh 0.9.0`](https://crates.io/crates/web-transport-iroh)).
- **Fallback & Cross-Language Bridges (Verified)**:
  - **`qmux` (Rust) & `@moq/qmux` (JS/TS, replacing deprecated `@moq/web-transport-ws`)**: Implements QUIC-style VarInt stream multiplexing (`STREAM`, `RESET_STREAM`, `STOP_SENDING`) over TCP, TLS, Unix domain sockets, and **WebSockets** (`https://` → `wss://`), providing a clean UDP-blocked fallback with the same session/stream semantics ([GitHub `moq-dev/web-transport`](https://github.com/moq-dev/web-transport), [`@moq/web-transport-ws` deprecation](https://classic.yarnpkg.com/en/package/@moq/web-transport-ws), [`@moq/qmux` API](https://doc.moq.dev/lib/js/api/qmux.html)).
  - **`web-transport-wasm`**: Wraps the native browser `WebTransport` API for Rust Wasm clients.
  - **`web-transport-node` (`@moq/web-transport`)**: Exposes the Quinn backend to Node.js via NAPI-RS.
  - **`web-transport-ffi` (`0.2.2`, Oct 14, 2026; `1,433 SLoC`)**: Generates **UniFFI** bindings for **Kotlin**, **Swift**, and **Python** backed by `web-transport-quinn` ([Crates.io `web-transport-ffi 0.2.2`](https://crates.io/crates/web-transport-ffi)).

## Comparative Matrix: `moq-dev/web-transport` vs. `wtransport`

| Dimension                                         | `moq-dev/web-transport` Workspace                                                                                                      | `BiagioFesta/wtransport`                                   | Implication for `developing-today/code`                                                                                                    |
| :------------------------------------------------ | :------------------------------------------------------------------------------------------------------------------------------------- | :--------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------- |
| **Primary Design Goal**                           | Minimal single-session-per-connection QUIC-like trait across many backends                                                             | Full-featured async HTTP/3 WebTransport stack over `quinn` | `moq-dev` fits `id` protocols that must span Iroh, browser Wasm, and fallback TCP/WS                                                       |
| **Session Pooling (Multi-Session / 1 QUIC Conn)** | **Intentionally omitted** (_"dial a new QUIC connection instead"_, [Docs.rs `web-transport-iroh`](https://docs.rs/web-transport-iroh)) | Supported per HTTP/3 WebTransport semantics                | Simplifies flow-control/capsule state (`WT_MAX_DATA`), at the cost of extra QUIC handshakes if many independent sessions target one origin |
| **Iroh / `noq` / `quiche` Support**               | **First-class** (`web-transport-iroh`, `web-transport-noq`, `web-transport-quiche`)                                                    | Quinn-only                                                 | Lets `id` reuse one protocol implementation over Iroh P2P and Cloudflare/browser HTTP/3                                                    |
| **UDP-Blocked Firewall Fallback**                 | **Built-in** via `qmux` / `@moq/qmux` over WebSockets/TCP                                                                              | None (app must build separate WebSocket layer)             | Eliminates duplicate sync framing for enterprise/hotel Wi-Fi where UDP 443 is blocked                                                      |
| **Android / Mobile Bindings**                     | `web-transport-ffi` (UniFFI Kotlin/Swift) + `rustls-platform-verifier` (`jni 0.22`)                                                    | None built-in                                              | Direct path for `Launchpad` Android Kotlin clients (note Android `Context` init caveat below)                                              |

## Design Trade-Offs & Failure Modes

1. **Single-Session-Per-Connection Trade-Off (Verified)**: `web-transport-iroh` explicitly avoids HTTP/3 session pooling over a single QUIC connection to keep the implementation tiny (`2.1K SLoC`) and avoid cross-session flow-control head-of-line interference ([Docs.rs `web-transport-iroh`](https://docs.rs/web-transport-iroh)). For `id` sync and `Super` dashboards, one session per peer/origin is ideal; for multi-tenant proxy fan-in, pooling-capable HTTP/3 servers (`wtransport` or Envoy) may save handshake overhead.
2. **QMux-over-WebSocket TCP Head-of-Line Blocking (Verified)**: While `qmux` preserves the `web-transport-trait` bidirectional/unidirectional stream API over WebSockets, underlying TCP still suffers head-of-line blocking under packet loss and cannot deliver truly unreliable UDP datagrams. Treat `qmux` strictly as a **degraded firewall fallback** behind native WebTransport/QUIC.
3. **Android `rustls-platform-verifier` `jni 0.22` Initialization Trap (Verified)**: In `web-transport-quinn 0.14.0`, `with_system_roots()` uses `rustls-platform-verifier`, which on Android requires an initialized `Application` `Context`, a registered `jni 0.22` `JavaVM`, and the verifier's bundled Kotlin component — otherwise `with_system_roots()` fails at runtime ([Docs.rs `web-transport-quinn 0.14.0`](https://docs.rs/crate/web-transport-quinn/latest)). Furthermore, upstream `web-transport-ffi` CI cross-compiles Android/iOS targets without running mobile emulator tests ([GitHub `moq-dev/web-transport`](https://github.com/moq-dev/web-transport)).
4. **Error-Code Space Mapping on `RecvStream` Drop (Verified)**: In `web-transport-iroh 0.9.0`, dropping a `RecvStream` sends application code `0` in the session's code space (mapped into HTTP/3 error codes in `H3Request` mode, sent unchanged in raw `QuicRequest` mode), and `0.9.0` introduced a breaking `CapsuleError(String)` variant requiring exhaustive match updates ([Crates.io `web-transport-iroh 0.9.0`](https://crates.io/crates/web-transport-iroh)).
5. **Draft Spec Drift Risk (Verified)**: Although `draft-ietf-webtrans-http3-17` entered WG Last Call in November 2026 ([IETF Datatracker](https://datatracker.ietf.org/wg/webtrans/)), final RFC publication can still shift capsule/setting codepoints; pinning compatible Rust + `@moq/qmux` versions in `developing-today/code` lockfiles is mandatory.

## Cross-Platform, Wasm & Android Implications

- **Browser Wasm (`Super` & `id` web)**: Compile shared Rust sync/RPC logic generic over `web-transport-trait`, binding `web-transport-wasm` in browsers (Chrome, Firefox, Safari `26.4+`) with automatic fallback to `@moq/qmux` over `wss://` when UDP/HTTP/3 is blocked or on older Safari builds.
- **Android (`Launchpad`)**: `web-transport-ffi` (`0.2.2`) demonstrates a clean UniFFI Kotlin binding architecture, though `id` Android builds should run real Android emulator/device TLS verification tests to catch `jni 0.22` / `rustls-platform-verifier` `Context` initialization failures early.
- **Iroh P2P (`id` & `Fleet`)**: `web-transport-iroh` (`0.9.0`) bridges `iroh` `1.x` (with December 2026 default post-quantum `X25519MLKEM768` key exchange and `noq::SendStream::set_affinity`, [Iroh Releases](https://github.com/n0-computer/iroh/releases)) directly into the same `web-transport-trait` interface used by browser clients — eliminating duplicate framing between native P2P and web-to-relay connections.

## Concrete Relevance to `developing-today/code`

1. **Unify `id` Browser, P2P, and Fallback Sync Under `web-transport-trait`**: Parameterize `id-sync` / hosted-relay session transport over `web-transport-trait` so native peers run `web-transport-iroh` (`0.9.0`), edge gateways run `web-transport-quiche` / `web-transport-noq`, browsers run `web-transport-wasm`, and UDP-blocked clients seamlessly degrade to `qmux` over WebSockets without rewriting sync framing.
2. **Verify Android `rustls-platform-verifier` + `jni 0.22` Handshake in `Launchpad` CI**: Because upstream `web-transport-ffi` only cross-compiles Android without emulator runs, add an explicit instrumented Android test verifying `with_system_roots()` TLS trust-store initialization before adopting `web-transport-quinn` / `web-transport-ffi` on mobile.
3. **Verified Facts vs. Unverified Claims**:
   - _Verified_: `draft-ietf-webtrans-http3-17` and `draft-ietf-webtrans-overview-14` WG Last Call (Nov 2, 2026); Safari/iOS `26.4` WebTransport support; `moq-dev/web-transport` crate topology (`web-transport-trait`, `web-transport-quinn 0.14.0`, `web-transport-noq`, `web-transport-quiche`, `web-transport-iroh 0.9.0`, `web-transport-wasm`, `qmux`, `web-transport-node`, `web-transport-ffi 0.2.2`); `web-transport-iroh` dual MIT/Apache-2.0 license, single-session-per-connection design, and `H3Request`/`QuicRequest` modes; Android `rustls-platform-verifier` `jni 0.22` requirement.
   - _Open Gap_: Throughput/CPU overhead benchmarks comparing `web-transport-iroh` `H3Request` mode vs. raw `QuicRequest` mode vs. `qmux` over WebSocket under 2–5% packet loss have not yet been measured on `id` workloads.

## Primary Citations & References

1. [GitHub — `moq-dev/web-transport`](https://github.com/moq-dev/web-transport) — Multi-backend Rust/JS workspace (`web-transport-trait`, `noq`, `quiche`, `iroh`, `qmux`, `web-transport-ffi`, `web-transport-node`).
2. [Crates.io — `web-transport-iroh v0.9.0` (Nov 22, 2026)](https://crates.io/crates/web-transport-iroh) — Dual MIT/Apache-2.0 license, `2.1K SLoC`, `H3Request` / `ConnectResponse` headers, `CapsuleError`, and `RecvStream` drop semantics.
3. [Docs.rs — `web-transport-iroh`](https://docs.rs/web-transport-iroh) — Single-session-per-connection design and `H3Request` vs. `QuicRequest` modes.
4. [Docs.rs — `web-transport-quinn v0.14.0`](https://docs.rs/crate/web-transport-quinn/latest) — Lazy dual-stack sockets, `rustls-platform-verifier`, and Android `Application` `Context` / `jni 0.22` requirements.
5. [Crates.io — `web-transport-ffi v0.2.2` (Oct 14, 2026)](https://crates.io/crates/web-transport-ffi) — UniFFI bindings for Kotlin, Swift, and Python (`1,433 SLoC`).
6. [IETF Datatracker — `draft-ietf-webtrans-http3-17` (Nov 2, 2026)](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http3/) — WebTransport over HTTP/3 WG Last Call specification (`0x54` uni streams, HTTP Datagrams, `WT_MAX_DATA` capsules).
7. [IETF Datatracker — `webtrans` Working Group](https://datatracker.ietf.org/wg/webtrans/) — WG Last Call status for `webtrans-http3-17`, `webtrans-http2`, and `webtrans-overview-14`.
8. [Media over QUIC Docs — `@moq/qmux` API](https://doc.moq.dev/lib/js/api/qmux.html) — QMux framing over WebSockets (succeeding deprecated [`@moq/web-transport-ws`](https://classic.yarnpkg.com/en/package/@moq/web-transport-ws)).
9. [GitHub — `n0-computer/iroh` Releases (Nov–Dec 2026)](https://github.com/n0-computer/iroh/releases) — Default post-quantum `X25519MLKEM768` key exchange (`#4757`) and `noq::SendStream::set_affinity` (`#4654`).
10. [DEV Community — Media over QUIC in 2026 (Jul 6, 2026)](https://dev.to/masonwritescode/media-over-quic-in-2026-a-hands-on-intro-for-web-devs-ddh) — Safari/iOS `26.4` WebTransport browser parity and NAB 2026 11-vendor interop.
