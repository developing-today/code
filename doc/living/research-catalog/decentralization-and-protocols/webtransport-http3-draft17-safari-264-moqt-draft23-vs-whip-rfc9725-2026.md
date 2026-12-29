# WebTransport over HTTP/3 (draft-17), Safari 26.4 Baseline & MOQT (draft-23) vs. WHIP (RFC 9725) (2026)

- **Slug**: `webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026`
- **Category**: Real-Time Transport, HTTP/3 & Media Protocols
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [MOQT & WebTransport Fallback Architecture for id Streaming Starter](./moqt-and-webtransport-fallback-architecture-for-id-streaming-starter.md)
  - [wtransport 0.6–0.7.2 Rust WebTransport over HTTP/3](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

In **2026**, **WebTransport over HTTP/3** crossed from Chrome-only experiment to full browser Baseline when **Safari 26.4** shipped WebTransport in **March 2026**, uniting Chrome, Edge, Firefox, and Safari on the same QUIC stream + unreliable datagram browser API ([Fora Soft MoQ 2026](https://www.forasoft.com/blog/article/media-over-quic-moq-streaming-2026), [Fora Soft WebTransport vs WHIP/MoQ](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)). By **November 2026**, IETF WebTransport reached `draft-ietf-webtrans-http3-17` and `draft-ietf-webtrans-http2-16` (November 2, 2026), **Media over QUIC Transport (`MOQT`)** reached `draft-ietf-moq-transport-22`/`23` (with **Meta moving Instagram Live ingest onto MoQ** in October 2026 and **Cloudflare `moq-rs`** + 11 vendors interoperating at NAB Show 2026), while **WHIP (`RFC 9725`)** remained the finalized Proposed Standard for immediate sub-second WebRTC contribution with **WHEP** in IESG review ([WebTransport vs WHIP vs MoQ Cheat Sheet 2026](https://cdn.prod.website-files.com/64e8910adc5a63966a68acea/6a15ba4987abccf819a28451_6a15ba473c4649c159133a0a_webtransport-whip-moq-cheatsheet.pdf)).

## 2. Protocol Comparison & Standards Maturity (Late 2026)

| Dimension                       | WebTransport + WebCodecs                                         | WHIP (`RFC 9725`) / WebRTC                                     | Media over QUIC (`MOQT`)                                                  |
| ------------------------------- | ---------------------------------------------------------------- | -------------------------------------------------------------- | ------------------------------------------------------------------------- |
| **Standards Status (Nov 2026)** | W3C WD (Mar 2026); `draft-ietf-webtrans-http3-17` & `http2-16`   | **RFC 9725** Proposed Standard (Mar 2025); WHEP in IESG review | `draft-ietf-moq-transport-22`/`23` (WG draft; 11-vendor NAB 2026 interop) |
| **Underlying Transport**        | HTTP/3 (`RFC 9114`) + QUIC (`RFC 9000`) + Datagrams (`RFC 9221`) | HTTP/1.1 or HTTP/2 signaling + ICE + DTLS-SRTP + UDP           | Raw QUIC (native) or WebTransport (browser)                               |
| **Steady-State Latency**        | ~65 ms (custom framing)                                          | ~95 ms                                                         | ~80 ms (with CDN-style relay fan-out)                                     |
| **Session Setup & Mobility**    | 1 RTT (0-RTT possible); QUIC Wi-Fi→cellular migration            | 1–3 RTT (ICE checks); renegotiates on network switch           | 1 RTT; QUIC connection migration                                          |
| **UDP/443 Blocked Fallback**    | HTTP/2 over TCP fallback loses unreliable datagrams              | Built-in TURN-over-TCP fallback                                | Inherits carrier (requires WS/WHIP/LL-HLS fallback)                       |
| **Best Fit in 2026**            | Custom client-server byte/frame pipe you control                 | Production sub-second browser ingest today                     | Sub-second CDN-scale pub/sub (2026 pilot, 2027 production)                |

## 3. Architecture & Operational Trade-Offs

- **WebTransport (`RFC 9220` Extended CONNECT)**: Eliminates WebRTC's SDP, ICE, and opaque jitter-buffer machinery, handing raw QUIC bidirectional/unidirectional streams and unreliable datagrams directly to JS/Wasm. Teams must own framing, congestion adaptation, and codec pipelines (e.g., WebCodecs H.264/AV1/Opus) ([Fora Soft WebTransport](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)).
- **MOQT Pub/Sub Relay Model**: Organizes live media into **Track Namespaces**, **Tracks**, and immutable **Objects** forwarded and cached by standard relays—avoiding bilateral vendor HLS/DASH negotiation and SFU mesh bookkeeping ([Fora Soft MoQ 2026](https://www.forasoft.com/blog/article/media-over-quic-moq-streaming-2026)). Production caveats in late 2026: no native browser MoQ API yet (relies on JS/Wasm libraries over WebTransport), and ad insertion/DRM/telemetry standards are still maturing.
- **UDP/443 Filtering Failure Mode**: Enterprise firewalls and restrictive cellular carriers still drop UDP/443. WebTransport's HTTP/2-over-TCP fallback (`draft-ietf-webtrans-http2-16`) restores connectivity but **loses unreliable datagrams** and reintroduces TCP head-of-line blocking, making a measured WebSocket or WHIP/LL-HLS fallback mandatory.

## 4. Cross-Platform, Wasm & Android Implications

- **Browsers & Wasm**: Baseline Safari 26.4 + Chrome + Edge + Firefox support lets Rust/Wasm clients open WebTransport sessions without WebRTC glue, while native Rust/Android apps speak raw QUIC directly to the same MOQT relays.
- **Mobile Networks**: QUIC connection migration preserves live ingest/sync sessions across Wi-Fi-to-5G handoffs where WebRTC requires full ICE restarts.

## 5. Concrete Relevance to `developing-today/code` (`id`, Cloudflare & Launchpad)

- **Browser-to-`id` / Relay Transport**: Now that WebTransport is Baseline across all four browser engines, `id` web clients can treat WebTransport as the primary low-latency stream/datagram pipe to Rust servers (`wtransport` / QUIC) with an explicit WebSocket fallback metric when UDP/443 is blocked.
- **Cloudflare Media & Live Fan-Out**: For sub-second live streaming or Discord Activity / collaborative room broadcasts, **WHIP (`RFC 9725`)** or **LL-HLS** (2–6 s) remain the lowest-risk 2026 production paths on Cloudflare, while **MOQT (`moq-rs`)** is the clean 2027 convergence target uniting ingest and CDN-scale fan-out on one protocol.

## 6. Verification & Epistemic Notes

- **Verified Facts**: Safari 26.4 March 2026 WebTransport Baseline, `draft-ietf-webtrans-http3-17` / `http2-16` (Nov 2, 2026), `draft-ietf-moq-transport-22`/`23`, `RFC 9725` WHIP Proposed Standard (Mar 2025), WHEP IESG review, nanocosmos IBC 2025 deployment, Meta Oct 2026 Instagram Live MoQ ingest, and NAB Show 2026 11-vendor interop are verified from published late-2026 protocol tracking and cheatsheets.
- **Estimated Metrics**: Indicative steady-state latencies (~65 ms / ~80 ms / ~95 ms) are practitioner reference figures from Fora Soft's 2026 engineering comparison and vary with codec GOP, jitter buffer, and edge distance.
