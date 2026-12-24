---
slug: media-over-quic-moqt-draft-23-webtransport-safari-264-and-cloudflare-relays-2026
title: "Media over QUIC (draft-ietf-moq-transport-23, Nov 2, 2026), Cross-Browser WebTransport (Safari/iOS 26.4) & 11-Vendor CDN Relay Interop"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - moq-rs-and-cloudflare-moq-relay-vs-hls-for-lan-streaming.md
---

# Media over QUIC (`draft-ietf-moq-transport-23`, Nov 2, 2026), Cross-Browser `WebTransport` (`Safari`/`iOS 26.4`) & 11-Vendor CDN Relay Interop

## Summary

2026 marked the inflection point for **Media over QUIC Transport (`MOQT`, `draft-ietf-moq-transport-23`, Nov 2, 2026)**: **`WebTransport`** finally shipped in **Safari and iOS 26.4** (joining Chromium and Firefox for full cross-browser QUIC web apps), while **11 vendors—including Cloudflare and AWS—demonstrated live `MoQ` relay interop at NAB Show 2026**, unifying WebRTC-class sub-second latency with CDN-style pub/sub fan-out over a single HTTP/3 / QUIC transport.

## Architecture & Evolution

- **How `MOQT` Works**:
  - **Producers** publish named objects (media frames/groups or arbitrary pub/sub chunks) into **tracks**; **Subscribers** subscribe to tracks and receive objects on independent QUIC unidirectional streams (eliminating TCP head-of-line blocking, with built-in TLS 1.3 and connection migration).
  - **Relays** sit in the middle and fan out tracks just like an HTTP CDN—unifying the low-latency path and the massive-scale path (unlike WebRTC SFUs vs. `2–6 s` LL-HLS/LL-DASH).
- **2026 Milestones**:
  - **Cross-Browser `WebTransport`**: Safari/iOS `26.4` joined Chromium and Firefox, making browser `MoQ` + `WebCodecs` playback a standard web app.
  - **11-Vendor Interop (NAB Show 2026)**: Ant Media, AWS, Bitmovin, Broadpeak, CacheFly, **Cloudflare**, Nomad Media, Norsk, Oracle, Red5, and Synamedia interoperated live.
  - **IETF Spec Progress**: Reached **`draft-ietf-moq-transport-23`** on Nov 2, 2026 (co-edited by Ian Swett, Google & Alan Frindell, Meta), with open-source Rust **`moq-rs`** for self-hosted publishers and relays.

## Design Trade-Offs & Failure Modes

- **Still a Moving Draft Spec**: `draft-ietf-moq-transport` evolved from `-17` (Mar 2026) to `-23` (Nov 2026)—wire compatibility still shifts between draft versions.
- **Strict HTTPS / Cert-Hash Dev Ergonomics**: `WebTransport` requires HTTP/3 + valid TLS (or explicit `serverCertificateHashes` in local dev—no casual self-signed WebSocket shortcuts), and browsers must pair `MoQ` with **`WebCodecs`** for decode/render.
- **Physics Still Applies**: Sub-second demos do not repeal the latency-vs-jitter-buffering trade-off on lossy mobile links.

## Cross-Platform, Wasm & Android Implications

- Runs natively in modern Chromium, Firefox, Safari, and iOS `26.4+` browsers (including embedded Discord Activities / WebViews!), plus Rust `moq-rs` native servers/clients.

## Concrete Relevance to `developing-today/code`

- **LAN / Discord Activity Streaming & Cloudflare**: Evaluate **[`moq-rs` + Cloudflare `MoQ` relay vs. Cloudflare HLS for LAN/Discord streaming](moq-rs-and-cloudflare-moq-relay-vs-hls-for-lan-streaming.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `draft-ietf-moq-transport-23` (Nov 2, 2026, Google/Meta editors), Safari/iOS `26.4` `WebTransport` support, NAB Show 2026 11-vendor interop (including Cloudflare & AWS), `WebTransport` HTTP/3 + `serverCertificateHashes` dev requirement, and `moq-rs` + `WebCodecs` stack are verified from `datatracker.ietf.org` and `dev.to` (Jul 6, 2026).

## Primary Citations

- [IETF Datatracker — `draft-ietf-moq-transport-23` (Media over QUIC Transport, Nov 2, 2026)](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)
- [DEV Community — Media over QUIC in 2026 (Safari/iOS `26.4` `WebTransport`, 11-Vendor NAB Interop & `moq-rs`, Jul 6, 2026)](https://dev.to/masonwritescode/media-over-quic-in-2026-a-hands-on-intro-for-web-devs-ddh)
