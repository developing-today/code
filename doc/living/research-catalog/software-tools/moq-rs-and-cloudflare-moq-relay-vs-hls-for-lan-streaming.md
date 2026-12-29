---
slug: moq-rs-and-cloudflare-moq-relay-vs-hls-for-lan-streaming
title: "Comparing moq-rs + Cloudflare MoQ Relay vs. Cloudflare HLS for Sub-Second LAN & Discord Activity Streaming"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - media-over-quic-moqt-draft-23-webtransport-safari-264-and-cloudflare-relays-2026.md
---

# Comparing `moq-rs` + Cloudflare `MoQ` Relay vs. Cloudflare HLS for Sub-Second LAN & Discord Activity Streaming

- **Status**: `r2` (promoted from `r1` starter draft on `2026-12-27`)
- **Tracking**: `Refs #20785`
- **Related**:
  - [Media over QUIC (`MOQT` `draft-23`, WebTransport Safari `26.4`, and Cloudflare Relays)](media-over-quic-moqt-draft-23-webtransport-safari-264-and-cloudflare-relays-2026.md)

## Executive Summary

For a LAN-hosted video bot fanning out live streams to `50+` concurrent viewers, **`moq-rs` + Cloudflare's `MoQ` relay** and **Cloudflare LL-HLS** solve fundamentally different operational constraints in late 2026. While `MOQT` over `WebTransport` reached cross-browser baseline support when Safari/iOS `26.4` shipped `WebTransport` in March 2026, two verified blockers govern immediate production deployment:

1. **Discord Activity Proxy Blocker (Decisive)**: Discord's official Activities Networking documentation explicitly states that all Activity iframe traffic routes through Discord's Cloudflare-Workers-backed proxy (`{clientId}.discordsays.com`) with strict Content Security Policy (CSP), that **WebRTC is not supported**, and that for **WebTransport**, _"While we currently only support websockets, we're working with our upstream providers to enable WebTransport."_ Consequently, **raw `MOQT` over `WebTransport` cannot run inside a Discord Activity iframe today**. Inside Discord Activities, live media must traverse mapped HTTP/LL-HLS (`fetch`) or WebSocket-tunneled media until Discord enables `WebTransport` on its proxy.
2. **IETF Draft Pinning & Wire Churn**: Between May 12 and November 2, 2026, the IETF `moq` working group published six `draft-ietf-moq-transport` revisions (`-18` through `-23`), each modifying wire encodings or control frames. Cloudflare's `cloudflare/moq-rs` repository pins **`draft-ietf-moq-transport-18`** (`moqt-18` ALPN for raw QUIC and HTTP/3 `WebTransport`, with `draft-07` on a separate branch), requiring exact wire-draft parity between publisher, relay, and browser subscriber.

Outside Discord's Activity sandbox (e.g., standalone web clients, `id` browser tabs, or native `Roc` / `Launchpad` viewers), `moq-rs` + `MoQ` relays provide sub-second fan-out with per-GOP object prioritization and CDN-style subscription deduplication. Inside Discord Activities today, **LL-HLS** (or WebSocket-framed fMP4/CMAF chunks through URL Mappings) remains the only standards-compliant, proxy-compatible transport.

## Architecture, Protocol Mechanics & State Model

### `cloudflare/moq-rs` Workspace & Relay Fan-Out

Cloudflare's `moq-rs` Rust workspace decomposes a `MOQT` live-streaming pipeline into modular crates:

- **`moq-transport`**: Core `draft-ietf-moq-transport-18` wire codec, session state machine, track namespace announcements, and object/group framing.
- **`moq-native-ietf`**: QUIC and HTTP/3 `WebTransport` transport bindings (`moqt-18` ALPN).
- **`moq-relay-ietf`**: Edge fan-out relay implementing **subscription deduplication** (pulling a single upstream track from the LAN ingest publisher regardless of viewer count), **in-memory object caching**, and **multi-subscriber fan-out**.
- **`moq-api`**: Redis-backed origin discovery service enabling relays to locate which ingest node publishes a given track namespace.
- **`moq-pub` / `moq-sub` / `moq-catalog`**: Reference fragmented-MP4 (fMP4) publisher, subscriber, and JSON catalog generator, interoperating with browser clients such as `video-dev/moq-js` and GStreamer's `gst-moq-pub`.
- **`moq-cat-mint`**: Common Access Token (CAT) minting utility for authenticating publish/subscribe sessions.

### Transport State Model: `MOQT` vs. LL-HLS vs. WebSocket Tunnel

| Dimension                                     | `moq-rs` + Cloudflare `MoQ` Relay (`MOQT`)                       | Cloudflare LL-HLS (`fetch` / HTTP/2-3)                           | WebSocket-Tunneled fMP4 / WebCodecs                     |
| :-------------------------------------------- | :--------------------------------------------------------------- | :--------------------------------------------------------------- | :------------------------------------------------------ |
| **Wire Transport**                            | QUIC streams/datagrams via `WebTransport` (`UDP/443`)            | HTTP/2 or HTTP/3 chunked `.m3u8` + CMAF/fMP4 parts               | Single TCP/TLS WebSocket (`WSS`)                        |
| **Discord Activity Proxy Support (Dec 2026)** | Blocked (`WebTransport` not yet enabled on Discord proxy)        | Supported via Developer Portal URL Mappings + `patchUrlMappings` | Supported via URL Mappings (`WebSocket` patched)        |
| **Head-of-Line (HoL) Blocking**               | Eliminated across independent GOPs (QUIC stream-per-group)       | Mitigated on HTTP/3; TCP HoL present on HTTP/2 fallback          | Present (single ordered TCP stream)                     |
| **Edge Fan-Out & Deduplication**              | Relay caches active objects and deduplicates upstream pulls      | Standard CDN edge caching of playlists and partial segments      | Requires custom edge worker / Durable Object fan-out    |
| **Typical Glass-to-Glass Latency**            | `200–400 ms` (author/industry claim; see Epistemic Boundaries)   | `2–6 s` (playlist + partial segment buffering)                   | `300–800 ms` on clean links; degrades under packet loss |
| **Firewall / Enterprise Traversal**           | Fails closed if `UDP/443` is blocked (no automatic TCP fallback) | Falls back transparently to HTTP/2 over `TCP/443`                | Always traverses `TCP/443`                              |
| **Wire Stability (Late 2026)**                | High churn (`draft-18` in `moq-rs` vs. `draft-23` at IETF)       | Mature RFC 8216 / Apple LL-HLS specification                     | Custom framing; stable under app ownership              |

### Discord Activity Proxy & CSP Mechanics

Per Discord's official Activities Networking guide:

- Every embedded Activity iframe executes under `{clientId}.discordsays.com` behind Discord's Cloudflare-Workers-backed proxy.
- Direct requests to external domains fail with `blocked:csp` unless mapped in the Discord Developer Portal's **URL Mappings** and rewritten at runtime via the Embedded App SDK's `patchUrlMappings` helper (which intercepts `fetch`, `WebSocket`, and `XMLHttpRequest.prototype.open`).
- Cross-site cookies inside the iframe require `SameSite=None; Partitioned` (CHIPS).
- Because neither `WebRTC` nor `WebTransport` is currently enabled through Discord's proxy, any LAN streaming bot targeting a Discord Activity cannot terminate `MOQT` directly inside the iframe.

## History, Evolution & Interop Reality (2026)

1. **Browser Baseline Unlock (March 2026)**: Safari and iOS `26.4` shipped `WebTransport`, closing the last major browser gap for `MOQT` web playback alongside Chromium and Firefox.
2. **NAB Show 2026 Interop**: Eleven vendors demonstrated cross-implementation `MOQT` interoperability at NAB Show 2026, validating relay-based sub-second live fan-out as a viable successor to WebRTC for one-to-many broadcasts.
3. **Rapid IETF Draft Churn (May–November 2026)**: Six `draft-ietf-moq-transport` revisions (`-18` through `-23`) landed in under six months. Because `MOQT` negotiates draft-specific ALPN tokens (e.g., `moqt-18`), upgrading a browser SDK (`moq-js`) without synchronously upgrading `moq-relay-ietf` and `moq-pub` causes immediate handshake rejection.

## Trade-Offs, Failure Modes & Benchmarks

### Failure Modes

- **Silent `UDP/443` Blocking**: Corporate VPNs, hotel Wi-Fi, and strict enterprise firewalls frequently drop `UDP/443`. Unlike HTTP/3 (which falls back to HTTP/2 over TCP via `Alt-Svc`), `WebTransport` over QUIC has no automatic TCP fallback in standard `MOQT` deployments; clients must implement an explicit fallback player (LL-HLS or WebSocket).
- **Draft Skew Across Relay & Client**: Deploying `cloudflare/moq-rs` (`draft-18`) against a client built for `draft-23` fails during ALPN/setup negotiation. Pin exact git commits across `moq-pub`, `moq-relay-ietf`, and `moq-js`.
- **Discord Proxy CSP / Mapping Drift**: Unmapped CDN redirect targets (e.g., 302 redirects from an origin manifest to a regional segment host) trigger `blocked:csp` inside Discord Activities unless every redirect host is covered by URL Mappings or proxied through a single mapped Worker origin.
- **LAN Uplink Congestion**: Even with `moq-relay-ietf` deduplicating `50+` downstream viewers to `1` upstream ingest stream, a LAN bot's residential uplink jitter can stall keyframes; `MOQT`'s priority-ordered group dropping degrades gracefully by shedding late non-reference frames, whereas a single-stream WebSocket tunnel queues stale frames until TCP buffers drain.

### Performance & Latency Signals

- **Author / Industry Claims**: Practitioner write-ups in 2026 report `200–400 ms` glass-to-glass latency for `MOQT` relay fan-out using `WebTransport` + `WebCodecs`, compared to `2–6 s` for standard Cloudflare LL-HLS (`3–10x` reduction in interactive lag).
- **Bandwidth Scaling for `50+` Viewers**: Both Cloudflare LL-HLS and `moq-relay-ietf` keep LAN egress strictly `O(1)` (`1` upstream encode stream into Cloudflare edge), avoiding the `O(N)` residential uplink collapse of direct peer-to-peer WebRTC fan-out.

## Cross-Platform, Wasm & Android Implications

- **Browser / Wasm (`id` Web Shell)**: `WebTransport` + `WebCodecs` is supported across desktop Chromium, Firefox, and Safari `26.4+`, allowing a Rust/Wasm or TypeScript client to decode fMP4/H.264/AV1 tracks with low GC pressure. However, inside a Discord Activity iframe, Wasm code calling `new WebTransport(...)` will fail until Discord enables proxy support.
- **Android (`Launchpad` / Native Mobile)**: Native Android clients can embed `moq-native-ietf` (`quinn`/QUIC over `UDP/443`) directly without browser CSP restrictions, pairing with `MediaCodec` hardware decode. On restrictive cellular/enterprise networks where `UDP/443` is throttled, retaining an LL-HLS fallback URL in the stream catalog prevents total playback failure.

## Epistemic Boundaries

- **Verified Facts**:
  - Discord's official Activities Networking guide explicitly states `WebRTC` is not supported and `WebTransport` is not yet supported on Discord's Activity proxy (`{clientId}.discordsays.com`), with only HTTP (`fetch`/`XHR`) and `WebSocket` currently supported via URL Mappings and `patchUrlMappings`.
  - `cloudflare/moq-rs` implements `draft-ietf-moq-transport-18` (`moqt-18` ALPN) across `moq-transport`, `moq-native-ietf`, `moq-relay-ietf`, `moq-api`, `moq-pub`, `moq-sub`, `moq-catalog`, and `moq-cat-mint`, with `draft-07` on a separate branch.
  - IETF Datatracker confirms six `draft-ietf-moq-transport` revisions (`-18` through `-23`) between May 12 and November 2, 2026.
- **Vendor & Author Claims**:
  - `200–400 ms` glass-to-glass latency for `MOQT` relays vs. `2–6 s` for LL-HLS, Safari/iOS `26.4` WebTransport shipping timeline, and 11-vendor NAB Show 2026 interop are reported by third-party engineering blogs and developer write-ups rather than independently benchmarked on this homelab's uplink.
- **Speculation & Open Questions**:
  - No public ETA exists for when Discord's upstream proxy providers will enable `WebTransport` for Activities.
  - Long-term convergence of `cloudflare/moq-rs` from `draft-18` to `draft-23+` (and eventual RFC) will require coordinated wire-version upgrades before treating `MOQT` as a set-and-forget protocol.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id` (Live Spectator & Discord Activity Streaming)**: Adopt a **dual-transport edge architecture**. Publish once from the LAN bot into Cloudflare (or a self-hosted `moq-relay-ietf` + LL-HLS packager): serve **LL-HLS** (or WebSocket-framed fMP4 through Discord URL Mappings) to Discord Activity iframes today, while exposing **`MOQT` (`moq-rs` pinned to `moqt-18`)** to standalone web/native spectators who want sub-second interactivity and automatic fallback when `UDP/443` is blocked.
- **`Roc` (ROC Arcade Live Spectator Feeds)**: For spectator broadcasts of ROC Arcade sessions outside Discord, `moq-pub` + `moq-relay-ietf` provides a clean Rust-native, `O(1)`-uplink transport that avoids WebRTC's SFU complexity while keeping glass-to-glass latency interactive enough for chat-driven play.
- **`Launchpad` (Android Companion & Mobile Viewer)**: Embed a native Rust `moq-native-ietf` subscriber behind a feature flag with LL-HLS fallback so Android viewers bypass browser CSP/Discord proxy limits while remaining resilient on `UDP/443`-blocked networks.
- **`Super` & `Fleet` (Edge Relay & Homelab Operations)**: Track `moq-rs` draft pins (`moqt-18`) explicitly in `Fleet` deployment manifests and `Super` service catalogs; when running `moq-api` with Redis for multi-relay origin discovery, isolate relay deployments so IETF draft bumps can roll out via blue/green ALPN namespaces without dropping active viewers.

## Primary Citations

- [Discord Developer Docs — Activities Networking, Proxy, CSP & WebTransport/WebRTC Status](https://docs.discord.com/developers/activities/development-guides/networking)
- [GitHub — `cloudflare/moq-rs` (`draft-ietf-moq-transport-18`, crates & ALPN)](https://github.com/cloudflare/moq-rs)
- [IETF Datatracker — `draft-ietf-moq-transport` Revision History (`-18` through `-23`)](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)
- [ForaSoft — Media over QUIC (`MoQ`) Application Development & Architecture (2026)](https://www.forasoft.com/blog/article/moq-application-development-architecture)
- [DEV Community — Media over QUIC in 2026: A Hands-On Intro for Web Devs](https://dev.to/masonwritescode/media-over-quic-in-2026-a-hands-on-intro-for-web-devs-ddh)
