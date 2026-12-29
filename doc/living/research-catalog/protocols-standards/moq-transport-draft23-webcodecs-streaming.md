---
slug: moq-transport-draft23-webcodecs-streaming
title: "Media over QUIC Transport (MOQT draft-23) + WebCodecs for Low-Latency Edge Streaming"
category: protocols-standards
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-02-01"
related_items:
  - http3-webtransport-masque-multipath-quic-2026.md
---

# Media over QUIC Transport (`MOQT draft-23`) + WebCodecs for Low-Latency Edge Streaming

## Executive Summary

**Media over QUIC Transport (`MOQT`)**—reaching **`draft-23`** on November 2, 2026 inside the IETF MoQ Working Group—pairs with **WebTransport** (HTTP/3 `draft-17`) and **WebCodecs** to unify **200–400 ms glass-to-glass latency** with **CDN-style edge fan-out** for thousands of concurrent viewers ([Fora Soft MoQ Architecture Guide, Dec 23, 2026](https://www.forasoft.com/blog/article/moq-application-development-architecture), [Fora Soft WebTransport vs. WHIP/MoQ, Nov 23, 2026](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)). Neither WebRTC SFUs (expensive stateful per-viewer peer connections) nor LL-HLS (2–5 s segment floor) deliver both properties simultaneously.

Two late-2026 milestones directly govern adoption for `developing-today` projects (including 50+ viewer edge broadcast activities): (1) **Safari shipped WebTransport in March 2026**, removing the iOS/macOS browser blocker ([Digital Samba MoQ Guide](https://www.digitalsamba.com/blog/media-over-quic-explained)); and (2) **Cloudflare's free beta MoQ relays currently recommend `MOQT draft-18`** (while keeping `draft-16` and `draft-14` endpoints live), meaning teams must pin a matching wire draft rather than assuming `draft-23` interop across public relays until the 2027 RFC freezes the wire format.

## History & Evolution

1. **Fragmented Streaming Triangle (2015–2024)**: Video engineers were forced to choose between WebRTC (sub-second interactive latency, poor CDN cacheability, complex SDP/ICE), LL-HLS/DASH (CDN-scalable, multi-second latency), and RTMP/SRT (ingest-only).
2. **IETF MoQ Working Group & Rapid Draft Churn (2024–2026)**: Co-edited by engineers from Cisco, Google, and Meta, `draft-ietf-moq-transport` underwent six wire-breaking revisions (`-18` through `-23`) between May 12 and November 2, 2026 ([Fora Soft MoQ Architecture Guide](https://www.forasoft.com/blog/article/moq-application-development-architecture)). Eleven vendors (including Cloudflare, AWS, Bitmovin, Ant Media, Red5, and Broadpeak) demonstrated live multi-vendor MoQ interoperability at NAB Show 2026, and Meta deployed MoQ for Instagram Live ingest ([Digital Samba MoQ Guide](https://www.digitalsamba.com/blog/media-over-quic-explained)).
3. **Browser Baseline & IESG Horizon (2026–2027)**: With Safari adding WebTransport in March 2026, all major browser engines support WebTransport + WebCodecs. The IESG hand-off originally targeted for December 2026 slipped into 2027, placing final RFC publication in 2027–2028.

## Architecture & Protocol Mechanics

### Three-Tier Publish/Subscribe Topology

MOQT operates as a transport-layer pub/sub CDN over QUIC (native apps) and WebTransport over HTTP/3 (browsers):

1. **Publishers**: Encode raw media (AV1, H.265/HEVC, H.264, Opus, AAC) via WebCodecs or native encoders (`moq-rs` / `hang`) and push **Tracks** composed of **Groups** (typically bounded by video keyframes / I-frames) containing ordered **Objects** (individual frames, audio packets, or timed metadata). Many production deployments keep RTMP/SRT at camera ingest and translate to MoQ at an edge gateway.
2. **Relays**: Stateless-at-media-layer QUIC relays cache the most recent seconds of Objects per Group and serve `SUBSCRIBE` requests. Regional edge relays chain upstream to origin relays on demand—giving broadcast fan-out (`50+` to `10,000+` viewers) without transcoding or decrypting payloads at the relay.
3. **Subscribers**: Send `SUBSCRIBE` for a track namespace/name (optionally anchored to the latest Group boundary for instant join without waiting for an arbitrary mid-GOP stream). Viewers switch ABR bitrates, audio languages, or camera angles by adding/dropping track subscriptions on the **same** QUIC/WebTransport connection.

### Congestion & Frame-Drop Policy: MOQT vs. WebRTC

Answering Key Question 2: how MOQT handles packet loss differs fundamentally from WebRTC's RTP/RTCP pipeline:

| Dimension                   | `MOQT` (QUIC Streams per Group + WebCodecs)                                                                                                                                                         | WebRTC (`RTP`/`SRTP` + NACK/FEC)                                                                          |
| :-------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------- |
| **Loss recovery primitive** | Independent QUIC unidirectional stream per Group (or Object) avoids cross-Group head-of-line blocking; sender/relay cancels stale Group streams via QUIC `RESET_STREAM` when newer keyframes arrive | Packet-level NACK retransmissions, ULPFEC/FlexFEC forward error correction, and PLI/FIR keyframe requests |
| **Congestion control**      | Standard QUIC CC (CUBIC / BBR) plus MOQT subscriber/publisher priority ordering (audio tracks > video base layer > enhancement layers)                                                              | GCC (Google Congestion Control) / TWCC tightly coupled to encoder bitrate                                 |
| **Stale frame handling**    | Relay drops or resets outdated Groups cleanly at Group boundaries—viewers skip straight to the next clean keyframe without visual smearing                                                          | Jitter buffer absorbs out-of-order packets; unrecovered P-frames freeze or smear until next PLI           |
| **Client decode control**   | Application owns exact `VideoDecoder` / `AudioDecoder` queue via WebCodecs (custom buffer depth, zero forced WebRTC jitter buffer)                                                                  | Browser WebRTC stack enforces internal playout delay and codec negotiation                                |

## Cloudflare MoQ Relay Support & Browser Matrix (`50+` Viewers)

Answering Key Question 1 (relevant to LAN-bot-to-50+ viewer streaming):

- **Cloudflare Beta Relay**: Cloudflare operates a public MoQ relay network (`moq-rs` compatible) that is **free during beta** as of Nov/Dec 2026 and recommends **`MOQT draft-18`** for new deployments while maintaining `draft-16` and `draft-14` endpoints ([Fora Soft WebTransport vs. WHIP/MoQ](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)).
- **Fan-Out Scaling**: A single upstream LAN publisher pushes 1 stream (e.g., 1080p60 H.264/AV1 + Opus) to the nearest Cloudflare MoQ relay; 50–500+ browser viewers subscribe from edge PoPs at `200–400 ms` latency without multiplying upstream LAN bandwidth.
- **Browser Support**: Chromium, Firefox, and Safari (since March 2026) all support WebTransport and WebCodecs; however, embedded WebViews (such as older Discord Activity / Android WebView shells) or restrictive UDP-blocking corporate networks still require an HTTP/2 WebTransport fallback or HLS/WHIP fallback lane.

## Trade-Offs, Failure Modes & Operational Gotchas

1. **Wire Draft Fragmentation (`draft-18` vs. `draft-23`)**: Because six wire-breaking drafts landed in six months, pinning both publisher (`moq-rs` / `hang`) and browser JS/Wasm client to the exact draft version supported by the target relay (e.g., `draft-18` for Cloudflare beta) is mandatory until RFC freeze.
2. **UDP / QUIC Firewall Blocking**: Roughly 5–10% of enterprise/campus networks block UDP/443. Without HTTP/2 WebTransport fallback or a parallel LL-HLS lane, affected viewers cannot connect.
3. **WebCodecs Hardware Decoder Quotas**: Browser `VideoDecoder` instances share OS hardware decode slots; opening multiple simultaneous MoQ tracks (e.g., multi-view grids) without closing inactive decoders exhausts GPU decode pipelines on mobile/Android devices.
4. **No Built-In E2EE or Auth Standard in Core Transport**: MOQT terminates TLS at each relay hop; private streams require application-layer frame encryption (e.g., SFrame/AEAD per Object) and bearer token validation on the WebTransport session handshake.

## Cross-Platform, Wasm & Android Implications

- **Rust + Wasm Unified Media Client**: A single Rust crate (`moq-rs` / `moq-lite`) compiles to native QUIC on Linux/macOS/Android and to WebTransport over `wasm-bindgen` in browsers, feeding raw compressed chunks directly into browser WebCodecs or Android `MediaCodec`.
- **Android Battery & Hardware Offload**: Pairing MOQT track subscriptions with Android `MediaCodec` hardware H.264/AV1 decode avoids software decoding battery drain while keeping glass-to-glass latency under `400 ms` over 5G.

## Epistemic Status

| Category                         | Claims                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| :------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Verified Facts**               | `draft-ietf-moq-transport` reached `-23` on Nov 2, 2026 after six wire-changing revisions (`-18` to `-23`) since May 2026; WebTransport reached HTTP/3 `draft-17` / HTTP/2 `draft-16` on Nov 2, 2026; WHIP is published as `RFC 9725`; Safari shipped WebTransport in March 2026; Cloudflare's beta MoQ relays are free during beta and recommend `draft-18` (with `-16` and `-14` still active); Meta uses MoQ for Instagram Live ingest; 11 vendors ran MoQ interop at NAB Show 2026. |
| **Vendor / Author Claims**       | Fora Soft reports `200–400 ms` glass-to-glass fan-out across MoQ relays and recommends a hybrid MoQ trunk with WebRTC/HLS fallback lanes until the IETF RFC finalizes.                                                                                                                                                                                                                                                                                                                  |
| **Speculation / Open Questions** | Post-beta Cloudflare MoQ relay egress/request pricing in 2027; exact timeline for Cloudflare beta relays upgrading from `draft-18` to `draft-23` / final RFC; reliability of WebTransport inside Discord's embedded Activity iframe across desktop and mobile clients.                                                                                                                                                                                                                  |

## Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Launchpad` & `Super`**: Strong candidate for low-latency (`< 400 ms`) spectator feeds of `#28437` ROC Arcade matches and live LAN-to-web streams (`50+` viewers) where a single upstream push fans out over Cloudflare MoQ relays without paying SFU per-viewer compute.
- **`id`**: Mints short-lived WebTransport session tokens and SFrame/AEAD room keys so private MoQ tracks remain access-controlled and end-to-end confidential across third-party relays.
- **`Fleet`**: Can host a self-hosted `moq-rs` relay container alongside `iroh-relay` for homelab LAN-to-edge ingest gateways (converting local OBS/FFmpeg SRT/RTMP feeds to MoQ).
- **`Roc`**: Pure Roc spectator/overlay state streams (scores, inputs, chat events) can ride as dedicated low-bitrate MOQT data tracks synchronized to the exact video Group timestamps.

## Related Catalog Entries

- [HTTP/3, WebTransport (`draft-17`), MoQ (`draft-23`), WHIP (`RFC 9725`) & Cooperative Multipath MASQUE (2026)](http3-webtransport-masque-multipath-quic-2026.md)

## Primary Citations

- [Fora Soft — Media over QUIC Architecture 2026: Build & Migration Guide (Dec 23, 2026)](https://www.forasoft.com/blog/article/moq-application-development-architecture)
- [Fora Soft — WebTransport Explained: vs WebRTC, WHIP and MoQ in 2026 (Nov 23, 2026)](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)
- [Digital Samba — Media over QUIC (MoQ) Explained: Streaming Guide 2026 (May 29, 2026)](https://www.digitalsamba.com/blog/media-over-quic-explained)
