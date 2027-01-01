# IETF `RTP over QUIC` (`RoQ`, `draft-ietf-avtcore-rtp-over-quic-14` & `sdp-roq`, `2025`–`2026`): Stalled WGLC Status, Datagram vs. Stream Mux, `imquic` & Why `MoQ` and `WebRTC` Win for `id` and `roc-arcade`

- **Category**: `decentralization-and-protocols`
- **Lane**: `research-library-lane2` (`lane2-b170`)
- **Status**: `r2` (Deep Research Complete)
- **Last Researched**: `2026-12-29`
- **Next Refresh**: `2027-06-29`
- **Tracking**: `Refs #20785`
- **Related**:
  - [Cloudflare `moq-rs` (`draft-18`) vs. `moq-dev`/`moq-lite` & WebTransport Wire Interop](./cloudflare-moq-rs-draft18-vs-moq-dev-moq-lite-and-webtransport-wglc-wire-interop-2026.md)
  - [WebTransport over HTTP/3 (`draft-17`), Safari `26.4` & MoQT (`draft-23`) vs. WHIP](./webtransport-http3-draft17-safari-264-moqt-draft23-vs-whip-rfc9725-2026.md)
  - [`SFrame` (`RFC 9605`) & MLS Key Management for WebRTC/MoQT E2EE](./sframe-rfc9605-and-mls-key-management-2025-2026-rtcrtpscripttransform-baseline-sfu-dtls-flaws-and-moqt-e2ee-for-id-and-cloudflare-2026.md)
  - [Rust Sans-IO WebRTC (`webrtc-rs 0.21` vs. `str0m` + `dimpl` DTLS)](./rust-sans-io-webrtc-late-2026-webrtc-rs-021-rtc-core-vs-str0m-dimpl-dtls-for-id-roc-arcade-and-fleet-2026.md)
  - [`dimpl` Pure-Rust Sans-IO DTLS 1.2/1.3 & DTLS-SRTP for `str0m`](./dimpl-2026-pure-rust-sans-io-dtls-12-13-forbid-unsafe-x25519mlkem768-psk-and-dtls-srtp-for-str0m-id-and-roc-arcade-2026.md)
  - [`RFC 10069` Multiple Paths for QUIC (`2026`)](./rfc-10069-multiple-paths-for-quic-2026-path-ids-per-path-pn-spaces-96bit-aead-nonces-and-mobile-handoff-for-id-and-iroh-2026.md)

## 1. Executive Summary

**RTP over QUIC (`RoQ`)** (`draft-ietf-avtcore-rtp-over-quic`) set out to map legacy Real-time Transport Protocol (`RFC 3550`) and RTCP packets onto QUIC streams and datagrams so existing SIP, WebRTC, and SFU ecosystems could inherit QUIC encryption, multiplexing, and congestion control without rewriting RTP packetizers. As of late 2026, however, the specification and ecosystem verdict is decisively clear:

- **Stalled Standardization Status**: [`draft-ietf-avtcore-rtp-over-quic-14`](https://datatracker.ietf.org/doc/draft-ietf-avtcore-rtp-over-quic/) (published March 20, 2025, Experimental track, AVTCORE WG milestone Feb 2026) **expired and stalled in Working Group Last Call**—still not an RFC as of late 2026 ([AVTCORE WG Tracker](https://datatracker.ietf.org/group/avtcore/), [Fora Soft, Jun/Nov 2026](https://www.forasoft.com/learn/video-surveillance/articles-vms/rtsp-rtp-surveillance-on-the-wire)). Its companion SDP Offer/Answer signaling draft ([`draft-ietf-avtcore-sdp-roq-00`](https://www.ietf.org/archive/id/draft-ietf-avtcore-sdp-roq-00.html), Oct 2025) was never formally adopted by a WG and expired in April 2026.
- **Ecosystem Momentum Shifted to `MoQ`**: Even leading WebRTC/RoQ experimenters (such as Meetecho's Lorenzo Miniero, author of the `imquic` QUIC/RoQ/MoQ testbed) pivoted primary focus from RoQ to **Media over QUIC (`MoQ`)** and MoQ-to-WebRTC bridging ([Meetecho Blog, Jul 2024 & Jun 2026](https://www.meetecho.com/blog/roq-n-roll/), [Meetecho Index](https://www.meetecho.com/blog/)).
- **Concrete Verdict for `id`, `fleet`, and `roc-arcade`**: **Do not adopt RoQ** for greenfield media streaming, LAN/Discord Activity video relays, or `roc-arcade` telemetry. RoQ has **zero native browser API** (browsers expose WebTransport/MoQ and WebRTC, never raw RoQ ALPN), lacks a finalized RFC, and loses to **MoQ** on relay startup time and CDN fan-out. Use **MoQ over WebTransport** for scalable low-latency streaming and **WebRTC (`str0m`/`dimpl`)** only where legacy browser/SIP peer interop is required.

## 2. Protocol Architecture & Wire Mechanics

Verified directly from [IETF Datatracker `draft-ietf-avtcore-rtp-over-quic`](https://datatracker.ietf.org/doc/draft-ietf-avtcore-rtp-over-quic/), [`draft-ietf-avtcore-sdp-roq-00`](https://www.ietf.org/archive/id/draft-ietf-avtcore-sdp-roq-00.html), and [Meetecho's RoQ prototype](https://www.meetecho.com/blog/roq-n-roll/):

- **ALPN & Flow Identifiers**:
  - Peers negotiate a draft-specific ALPN (e.g., `roq-10` in revision 10) over a standard QUIC connection.
  - Multiplexed RTP and RTCP streams are demultiplexed using **RoQ Flow Identifiers** prefixed to QUIC datagrams or unidirectional streams.
- **Three RTP Encapsulation Modes**:
  1. **QUIC `DATAGRAM` frames (`RFC 9221`)**: Unreliable, zero head-of-line (HoL) blocking; closely mirrors UDP/SRTP delivery while reusing QUIC's TLS 1.3 handshake and connection migration.
  2. **One RTP packet per QUIC `STREAM`**: Reliable per-packet delivery without cross-packet HoL blocking, at the cost of higher stream-header and state overhead.
  3. **Multiple RTP packets per QUIC `STREAM`** (e.g., frame- or GoP-aligned): Amortizes stream framing overhead across a media frame while isolating stalls to that single stream/frame.
- **Congestion Control & Reduced RTCP**:
  - Because every RoQ flow rides inside a congestion-controlled QUIC connection, QUIC's connection-level congestion controller acts as an **RTP Circuit Breaker (`RFC 8083`)** automatically without extra RoQ-specific rules ([`sdp-roq-00`](https://www.ietf.org/archive/id/draft-ietf-avtcore-sdp-roq-00.html)).
  - Endpoints can query local QUIC transport state (RTT, loss, delivery rate) to drive media rate adaptation and reduce RTCP feedback chatter (normally ~5% overhead in classic RTP/RTCP, though `RFC 8888` RTCP congestion feedback remains optional).

## 3. History, Status & Ecosystem Reality (`2022`–`2026`)

| Milestone                             | Date         | Status / Significance                                                                                                                                                                               | Source                                                                                                                                                         |
| :------------------------------------ | :----------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `draft-engelbart-rtp-over-quic`       | Jun 2022     | Initial individual proposal adopted by IETF AVTCORE WG                                                                                                                                              | [AVTCORE WG](https://datatracker.ietf.org/group/avtcore/)                                                                                                      |
| Meetecho `RoQ` & `imquic` Prototypes  | Jul–Sep 2024 | Bridged two WebRTC PeerConnections over RoQ (`savetodisk`/`playfromdisk` IVF demos), then shifted focus to MoQ + WebRTC interop                                                                     | [Meetecho RoQ](https://www.meetecho.com/blog/roq-n-roll/), [Meetecho MoQ](https://www.meetecho.com/blog/moq-webrtc/)                                           |
| `draft-ietf-avtcore-rtp-over-quic-14` | Mar 20, 2025 | Latest published revision (33 pages); entered WGLC with Feb 2026 Experimental RFC target, then **expired and stalled**                                                                              | [IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-avtcore-rtp-over-quic/)                                                                         |
| `draft-ietf-avtcore-sdp-roq-00`       | Oct 11, 2025 | Unadopted SDP Offer/Answer signaling draft for SIP/WebRTC RoQ negotiation; expired Apr 14, 2026                                                                                                     | [IETF Archive](https://www.ietf.org/archive/id/draft-ietf-avtcore-sdp-roq-00.html)                                                                             |
| Late-2026 Industry Verdict            | Jun–Nov 2026 | Explicitly ruled out for production surveillance/camera fleets due to expired draft status; `MoQ` (`MD2G-Cast`, `MultiMoQ`, Cloudflare relays) and `imquic` MoQ demos dominate real-time QUIC media | [Fora Soft](https://www.forasoft.com/learn/video-surveillance/articles-vms/rtsp-rtp-surveillance-on-the-wire), [Meetecho Blog](https://www.meetecho.com/blog/) |

## 4. Comparative Matrix & Benchmarks: `RoQ` vs. `MoQ` vs. `WebRTC`

Grounded in [ResearchGate Remote Rendering Study (May 2025)](https://www.researchgate.net/publication/392167970_Streaming_Remote_rendering_services_Comparison_of_QUIC-based_and_WebRTC_Protocols), [Meetecho MoQ/WebRTC analysis](https://www.meetecho.com/blog/moq-webrtc/), and [IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-avtcore-rtp-over-quic/):

| Dimension                | `RTP over QUIC` (`RoQ`)                                                                                             | `Media over QUIC` (`MoQ`)                                                                  | `WebRTC` (`ICE` + `DTLS-SRTP`)                           |
| :----------------------- | :------------------------------------------------------------------------------------------------------------------ | :----------------------------------------------------------------------------------------- | :------------------------------------------------------- |
| **IETF Status (`2026`)** | Expired draft `-14` (stalled in WGLC)                                                                               | Active WG drafts (`draft-22`/`23`) with live CDN/relay interop                             | Mature RFCs (`RFC 8825`+)                                |
| **Topology**             | Point-to-point / SFU-to-SFU                                                                                         | Pub/Sub with cacheable **relays** (1-to-N fan-out)                                         | Peer-to-peer or SFU                                      |
| **Browser Support**      | **None** (no native browser RoQ API)                                                                                | **Baseline** via WebTransport (Safari `26.4`, Chrome, Firefox)                             | Universal (`RTCPeerConnection`)                          |
| **Connection Startup**   | Fast (QUIC handshake skips ICE/DTLS/SDP), **slower than MoQ** because end-to-end transmission starts post-handshake | **Fastest** (~60% faster than WebRTC; relays already hold active tracks ready to redirect) | Slowest (signaling + ICE + DTLS + SRTP negotiation)      |
| **Latency (Wi-Fi / 5G)** | ~30% lower latency expected vs. WebRTC in XR remote-rendering tests                                                 | Comparable ~30% latency improvement + relay scalability                                    | Higher startup/signaling overhead; mature jitter buffers |
| **Legacy RTP Reuse**     | Native (carries RTP/RTCP directly; zero H.264 NAL re-packetization)                                                 | Requires RTP↔MoQ object translation (e.g., H.264 Annex B vs. RTP NAL rules)                | Native RTP/SRTP                                          |

## 5. Failure Modes & Design Trade-Offs

1. **Flow Identifier Collisions in Mixers (`CAUTION` Mux Category)**: [`draft-ietf-avtcore-sdp-roq-00`](https://www.ietf.org/archive/id/draft-ietf-avtcore-sdp-roq-00.html) flags SDP multiplexing as `CAUTION`: an RTP mixer combining multiple incoming RoQ streams onto a single QUIC connection must rewrite overlapping RoQ Flow Identifiers.
2. **Unresolved Multipath QUIC (`RFC 10069`) Interaction**: `sdp-roq-00` explicitly deferred how RoQ's single-5-tuple SDP assumptions break when QUIC Multipath (`RFC 10069`) activates multiple simultaneous paths.
3. **Stream-Mode Head-of-Line Blocking vs. Datagram MTU Fragmentation**: Putting multiple RTP packets on one QUIC stream re-introduces intra-frame HoL blocking under loss; using QUIC datagrams avoids HoL blocking but requires strict RTP payload sizing below the path QUIC datagram MTU.
4. **No Relay/CDN Caching Model**: Unlike MoQ's object/track pub-sub model (which Cloudflare and edge relays can cache and fan out to thousands of subscribers), RoQ is fundamentally an opaque point-to-point RTP tunnel.

## 6. Cross-Platform, Wasm & Android Implications

- **Browser / Wasm (`id` Web & `roc-arcade` Web)**: Because browsers do not expose raw QUIC sockets or arbitrary ALPNs (`roq-14`), Wasm/browser clients **cannot** speak RoQ. Any browser-facing media transport must use **WebTransport + MoQ** or **WebRTC**.
- **Android / Native Rust (`id` Mobile & `fleet`)**: While a native Rust app using `noq`/`quinn` _could_ implement RoQ's minimal framing in a few hundred lines, doing so creates a dead-end protocol island incompatible with browser clients and Cloudflare's MoQ relays.

## 7. Concrete Relevance & Actionable Decision for `developing-today/code`

1. **Explicit Non-Adoption Record (`id`, `fleet`, `roc-arcade`, Discord Activity Streaming)**:
   - Record **RoQ as Do-Not-Adopt** for greenfield media/streaming architectures. Standardize on **MoQ over WebTransport** for scalable 1-to-N low-latency streams (e.g., LAN/Discord Activity video relays or `roc-arcade` spectator feeds) and **`str0m`/`dimpl` WebRTC** only when legacy `RTCPeerConnection` compatibility is mandatory.
   - Only revisit RoQ if a future `fleet` workload must bridge legacy **SIP / RTSP / GStreamer RTP** servers across WAN links without re-packetizing H.264 NAL units—and even then, wait for AVTCORE to revive and publish an actual RFC.

## 8. Newly Discovered Related Items & Research Queue

- **Meetecho `imquic` (`2025`–`2026`)**: Open-source C QUIC testbed library unifying WebTransport, RoQ, and MoQ-to-WebRTC bridging (useful reference for protocol-bridge edge cases).
- **`RFC 10034` (Aug 2026 — RTP Payload Format for Volumetric Video) & `MultiMoQ` / `MD2G-Cast` (Aug 2026)**: Emerging volumetric/XR media streaming formats over MoQ and multi-access QUIC.

## 9. Primary References

- [IETF Datatracker — `draft-ietf-avtcore-rtp-over-quic` (`-14`, Expired / Stalled in WGLC)](https://datatracker.ietf.org/doc/draft-ietf-avtcore-rtp-over-quic/)
- [IETF Datatracker — AVTCORE Working Group Documents](https://datatracker.ietf.org/group/avtcore/)
- [IETF Archive — `draft-ietf-avtcore-sdp-roq-00`: SDP Offer/Answer for RTP over QUIC (Oct 11, 2025)](https://www.ietf.org/archive/id/draft-ietf-avtcore-sdp-roq-00.html)
- [Fora Soft — RTSP vs. RTP vs. ONVIF & Late-2026 RoQ Draft Status (Jun/Nov 2026)](https://www.forasoft.com/learn/video-surveillance/articles-vms/rtsp-rtp-surveillance-on-the-wire)
- [Meetecho Blog — RoQ 'n' Roll! Playing with RTP over QUIC (Jul 25, 2024)](https://www.meetecho.com/blog/roq-n-roll/)
- [Meetecho Blog — Getting Media over QUIC (MoQ) and WebRTC to Like Each Other (Sep 2, 2024)](https://www.meetecho.com/blog/moq-webrtc/)
- [Meetecho Blog — `imquic` & 2026 MoQ/WebRTC Interop Posts (Jun–Jul 2026)](https://www.meetecho.com/blog/)
- [ResearchGate — Streaming Remote Rendering Services: Comparison of QUIC-Based (`MoQ`, `RoQ`) and WebRTC Protocols (May 2025)](https://www.researchgate.net/publication/392167970_Streaming_Remote_rendering_services_Comparison_of_QUIC-based_and_WebRTC_Protocols)
- [ResearchGate — Media over QUIC: Initial Testing, `MD2G-Cast` & `MultiMoQ` (Aug 2026)](https://www.researchgate.net/publication/371444232_Media_over_QUIC_Initial_Testing_Findings_and_Results)
