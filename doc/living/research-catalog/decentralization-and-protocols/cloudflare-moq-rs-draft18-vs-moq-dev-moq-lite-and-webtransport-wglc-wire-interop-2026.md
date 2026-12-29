# `cloudflare/moq-rs` (`draft-18`) vs. `moq-dev/moq` (`moq-lite`) and WebTransport WGLC Wire-Interop Audit (Late 2026)

- **Catalog Lane:** Decentralization & Protocols (`lane2-b069`)
- **Status:** Living research reference (late-December 2026 audit)
- **Tracking:** `Refs #20785`
- **Scope:** Concrete Rust relay/client implementation audit of [cloudflare/moq-rs](https://github.com/cloudflare/moq-rs) (`draft-ietf-moq-transport-18`) vs. [moq-dev/moq](https://github.com/moq-dev/moq) (`moq-lite` + `hang`), IETF wire-draft fragmentation against `draft-ietf-moq-transport-23`, and WebTransport WG Last Call (`draft-ietf-webtrans-http3-17` / `http2-16` / `overview-14`) deployment boundaries for `developing-today/code` (`id`, `fleet`, `super`, and Cloudflare edge streaming/pub-sub).

## Executive Summary

By late 2026, browser support for **WebTransport** has reached Baseline—[Safari 26.4 shipped WebTransport in March 2026](https://blog.codercops.com/blog/webtransport-explained-websocket-alternative-2026) alongside Chrome, Edge, and Firefox ([WebRTC.ventures](https://webrtc.ventures/2026/04/webtransport-is-now-baseline-what-it-means-for-real-time-media/))—and all three core IETF WebTransport specifications entered **Working Group Last Call (Proposed Standard)** on **November 2, 2026**: `draft-ietf-webtrans-http3-17`, `draft-ietf-webtrans-http2-16`, and `draft-ietf-webtrans-overview-14` ([IETF WebTrans WG](https://datatracker.ietf.org/wg/webtrans/), [draft-ietf-webtrans-http3-17](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http3/)).

At the Media over QUIC Transport (**MOQT**) layer above it, however, **wire-draft fragmentation is still the #1 integration hazard**:

1. **IETF Spec vs. Relay Code Drift:** The IETF spec reached **`draft-ietf-moq-transport-23`** on November 2, 2026 (with publication request to IESG logged in December 2026) ([draft-ietf-moq-transport-23](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)), whereas [cloudflare/moq-rs](https://github.com/cloudflare/moq-rs) explicitly targets **`draft-ietf-moq-transport-18`** (negotiating raw QUIC ALPN `moqt-18` or WebTransport HTTP/3 `moqt-18`, with `draft-07` preserved on a legacy branch). Both peers must match the exact draft number; crates.io versions do **not** reflect the wire draft of a git checkout.
2. **Two Competing Rust Implementation Families:**
   - **[cloudflare/moq-rs](https://github.com/cloudflare/moq-rs):** Modular IETF-focused Rust workspace (`moq-transport`, `moq-native-ietf`, `moq-relay-ietf`, `moq-api` with Redis origin discovery, `moq-pub`, `moq-sub`, `moq-catalog`, `moq-clock-ietf`, and `moq-cat-mint` for Common Access Tokens).
   - **[moq-dev/moq](https://github.com/moq-dev/moq):** Implements **`moq-lite`** ([draft-lcurley-moq-lite-02](https://datatracker.ietf.org/doc/draft-lcurley-moq-lite-02)) and `hang` with compatibility bridges for IETF `moq-transport` drafts, allowing hybrid self-hosted `moq-relay` + managed CDN (`moq.pro` / Cloudflare) fan-out on the same broadcast.
3. **Reverse-Proxy & Server Runtime Gaps Persist:** Despite browser Baseline, traditional reverse proxies (e.g., Nginx lacks HTTP/3 upstream support) cannot natively proxy WebTransport-over-H3 sessions without either raw UDP forwarding or waiting for WebTransport-over-HTTP/2 (`draft-ietf-webtrans-http2-16`) upstream multiplexing; Node.js still lacks native built-in WebTransport server support, relying on `@fails-components/webtransport` (C++ `libquiche` bindings), making **Rust (`wtransport` / `quiche` / `moq-rs`)** the cleanest self-hosted server path ([WebTransport Explained](https://blog.codercops.com/blog/webtransport-explained-websocket-alternative-2026)).

## Wire-Protocol & Implementation Comparison Matrix

| Dimension                | `cloudflare/moq-rs` (IETF Track)                                                                                                                                                    | `moq-dev/moq` (`moq-lite` Track)                                                              | IETF Standards Baseline (Late 2026)                                                                 |
| :----------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------- |
| **Wire Draft & ALPN**    | `draft-ietf-moq-transport-18` (`moqt-18` ALPN over raw QUIC or HTTP/3 WebTransport); legacy `draft-07` branch                                                                       | `moq-lite` + `hang` with IETF `moq-transport` draft compatibility                             | `draft-ietf-moq-transport-23` (Nov 2, 2026; IESG publication requested Dec 2026)                    |
| **Relay & Fan-Out**      | `moq-relay-ietf` (subscription deduplication + caching/fan-out) + `moq-api` (Redis-backed origin discovery)                                                                         | Self-hosted `moq-relay` composable with managed CDNs (`moq.pro`, Cloudflare) on one broadcast | Pub/sub relay mesh with namespace prefix matching & reserved namespaces                             |
| **Delivery Modes**       | Both stream (`subgroup`) and datagram delivery; `DYNAMIC_GROUPS` + `NEW_GROUP_REQUEST`; standalone & joining `FETCH`                                                                | Track/group streaming tuned for sub-second live media (`hang`) and non-media pub/sub          | Independent QUIC streams (no HoL blocking) + unreliable HTTP Datagrams (`0x54` uni stream in WT-H3) |
| **Auth & Tokens**        | `moq-cat-mint` CLI minting **Common Access Tokens (CAT)** for authenticated relays                                                                                                  | Relay/CDN token auth                                                                          | Compatible with CAT and Privacy Pass anonymous tokens                                               |
| **Known Gaps / Caveats** | `REQUEST_UPDATE` only supports `NEW_GROUP_REQUEST` (not `FORWARD`); joining `FETCH` on `PUBLISH`-created subscriptions returns `NOT_SUPPORTED`; strict peer draft lockstep required | Divergence risk between `moq-lite` ergonomics and final IESG `moq-transport` RFC wire format  | Nginx H3 upstream gap; Node.js lacks native WebTransport server                                     |

## Deep Technical Audit

### 1. WebTransport over HTTP/3 (`draft-ietf-webtrans-http3-17`) Wire Mechanics

The November 2, 2026 WG Last Call draft ([draft-ietf-webtrans-http3-17](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http3/)) locks down key operational primitives relevant to custom Rust relays and Cloudflare edge bridges:

- **Session Handshake:** Extended `CONNECT` with `:scheme` = `https`, mandatory `:authority` and `:path`, and mandatory `Origin` header for browser clients (`RFC 6454`). Session lifetime is bound to the `CONNECT` stream.
- **Unidirectional Streams & Datagrams:** Unidirectional WebTransport streams carry HTTP/3 stream type `0x54` followed by varint `session ID` and payload. Datagrams ride unmodified inside HTTP Datagrams (`RFC 9297` payload field), enabling fire-and-forget delivery alongside reliable streams on one QUIC connection.
- **Flow Control & Pooling:** Endpoints issue `WT_MAX_DATA` and `WT_MAX_STREAMS` capsules as data/streams are consumed. Servers that decline session pooling signal quota `1` via HTTP RateLimit headers.
- **Early Data Ordering:** Server streams and datagrams can arrive before the `2xx` `CONNECT` response; clients and relays must buffer or tolerate early frames cleanly.

### 2. `cloudflare/moq-rs` Component Map & Non-Media Pub/Sub Utility

Beyond fMP4 video (`moq-pub`, `moq-catalog`, `video-dev/moq-js`, `gst-moq-pub`), [cloudflare/moq-rs](https://github.com/cloudflare/moq-rs) explicitly demonstrates **media-agnostic real-time pub/sub** via `moq-transport` and `moq-clock-ietf`:

- **Core Protocol Crates:** `moq-transport` (media-agnostic MoQT state machine) and `moq-native-ietf` (QUIC/TLS transport utilities).
- **Relay & Discovery Tier:** `moq-relay-ietf` deduplicates upstream subscriptions and fans out to subscribers; `moq-api` coordinates origin discovery across relays using Redis.
- **Access Control:** `moq-cat-mint` generates **Common Access Tokens (CAT)** for testing relays that enforce token-gated publish/subscribe permissions.
- **Supported Control Surface (`draft-18`):** `SETUP`, `PUBLISH_NAMESPACE`, `SUBSCRIBE`, `SUBSCRIBE_NAMESPACE`, `SUBSCRIBE_TRACKS`, `TRACK_STATUS`, publisher-initiated `PUBLISH`/`REQUEST_OK`/`PUBLISH_DONE`, `DYNAMIC_GROUPS`/`NEW_GROUP_REQUEST`, and standalone + joining `FETCH` (except joining `FETCH` on `PUBLISH`-initiated tracks, which currently returns `NOT_SUPPORTED`).

## Concrete Relevance to `developing-today/code`

1. **Pin Exact Wire Drafts in Workspace CI (`id` / `fleet`):** Until `draft-ietf-moq-transport` stabilizes as an RFC, any `developing-today/code` Rust crate or browser client speaking MoQT must pin the exact git commit and wire ALPN (`moqt-18` for `cloudflare/moq-rs` or matching `moq-lite` revision for `moq-dev/moq`) rather than relying on crates.io semver alone.
2. **Rust-First WebTransport Edge Termination:** Because Nginx lacks HTTP/3 upstream proxying and Node.js lacks native WebTransport servers, terminate browser WebTransport sessions directly in Rust (`wtransport` / `cloudflare/moq-rs` / Cloudflare edge) rather than behind an Nginx reverse proxy.
3. **Evaluate `moq-cat-mint` (CAT) vs. Privacy Pass for Relay Auth:** For private/semi-private real-time broadcasts (e.g., `id` live telemetry, ROC Arcade spectator streams, or LAN/edge relay fan-out), pairing `moq-relay-ietf` with CAT tokens provides lightweight stateless publish/subscribe authorization without round-tripping an auth database on every frame.

## Related Research Catalog Entries

- [WebTransport HTTP/3 `draft-17`, Safari 26.4, MOQT `draft-23` vs. WHIP RFC 9725 (2026)](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
- [MOQT & WebTransport Fallback Architecture for `id` Streaming (Starter)](./moqt-and-webtransport-fallback-architecture-for-id-streaming-starter.md)
- [`wtransport` 0.6 to 0.7.2 (2025–2026): Rust WebTransport over HTTP/3, Quinn `accept_with_headers` & Browser-to-Rust Streams](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- [Privacy Pass RFC 9576–9578 Anonymous Tokens for Edge & MoQ (2026)](./privacy-pass-rfc9576-to-rfc9578-anonymous-tokens-for-edge-and-moq-2026.md)
- [Cloudflare `quiche` 0.26 to 0.30.2: BoringSSL 5 PQ, Zero-Copy Datagrams & FFI Hardening (2026)](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
