---
slug: moqt-draft-23-vs-cloudflare-hls-for-lan-bot-streaming
title: "Evaluating MOQT draft-23 (WebTransport) vs. Cloudflare HLS for Low-Latency LAN-to-Discord Activity Streaming"
category: software-tools
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - media-over-quic-moqt-draft-23-webtransport-and-sub-second-cdn-streaming-2026.md
  - http3-quic-webtransport-draft17-and-moqt-draft23-production-2026.md
  - cloudflare-workerd.md
  - iroh-090-blobs-irpc-webtransport-2026.md
---

# Evaluating `MOQT draft-23` (`WebTransport`) vs. Cloudflare HLS for Low-Latency LAN-to-Discord Activity Streaming

## Executive Summary & Epistemic Classification

For streaming a LAN bot's live video feed to `~50+` concurrent viewers inside a **private Discord Activity**, **Cloudflare LL-HLS / HLS remains the immediate production-safe transport**, while **`MOQT` (`draft-ietf-moq-transport-23`) over `WebTransport` is currently blocked for direct Discord Activity deployment** by two concrete constraints: (1) **Discord's Activity sandbox proxy** routes external network requests through configured HTTPS/WSS URL Mappings to conceal user IPs and enforce CSP, which works seamlessly with HTTP-based HLS/LL-HLS but does not transparently expose arbitrary direct UDP/QUIC `WebTransport` endpoints; and (2) **wire-draft fragmentation**—Cloudflare's own open-source Rust relay (`cloudflare/moq-rs`) targets `draft-ietf-moq-transport-18` (ALPN `moqt-18`) and explicitly refuses mismatched draft revisions, meaning `draft-23` clients cannot interoperate with `moq-rs` until both sides pin the same draft.

### Separation of Verified Facts, Vendor/Author Claims, and Speculation

- **Verified Facts (Primary Docs, Specs & Repo READMEs)**:
  - Discord Activities execute inside a sandboxed environment routed through a **Discord proxy** to hide users' IP addresses and block unapproved endpoints; developers configure external origins via **URL Mappings** in the Discord Developer Portal ([Discord Developer Docs — Activities Networking](https://docs.discord.com/developers/activities/development-guides/networking)).
  - Cloudflare's `cloudflare/moq-rs` repository (`moq-transport`, `moq-relay-ietf`, `moq-pub`, `moq-sub`, `moq-catalog`, `moq-cat-mint`) implements **`draft-ietf-moq-transport-18`** (using ALPN `moqt-18` on raw QUIC and HTTP/3 `moqt-18` application-protocol negotiation on WebTransport), explicitly rejects older or mismatched wire drafts, and notes that both peers must match the exact draft revision ([GitHub — `cloudflare/moq-rs`](https://github.com/cloudflare/moq-rs); [`moq-relay-ietf` README](https://github.com/cloudflare/moq-rs/blob/main/moq-relay-ietf/README.md)).
  - `moq-relay-ietf` supports per-scope Common Access Token (CAT) bearer authorization (`SETUP AUTHORIZATION TOKEN`), deduplicated fan-out, and `FETCH` / `SUBSCRIBE` forwarding, but its standalone binary currently has a documented limitation where enforced token scopes reject unauthenticated inter-relay peers (`--api` / `--announce` clusters) ([`moq-relay-ietf` README](https://github.com/cloudflare/moq-rs/blob/main/moq-relay-ietf/README.md)).
  - In Apple's LL-HLS specification, `PART-HOLD-BACK` requires at least three parts (with `1s` recommended part duration), placing practical LL-HLS glass-to-glass latency at `2–5 seconds` (vs. `15–30 seconds` for classic HLS) while remaining fully cacheable across standard HTTP/2 CDNs such as Cloudflare ([Fora Soft — WebRTC vs. HLS vs. LL-HLS 2026](https://www.forasoft.com/blog/article/webrtc-video-steaming-app-vs-hls)).
- **Vendor / Author Claims**:
  - Streaming engineering analyses report that LL-HLS scales effortlessly to `100K+` concurrent viewers on standard CDNs without SFU CPU bottlenecks (compared to ~`250` A/V viewers per CPU core on a single `mediasoup` WebRTC SFU worker), at the cost of higher HTTP request volume (~`7,200` requests/hour per viewer with `1s` parts, rising to ~`36,000`/hour with `0.2s` parts) ([Fora Soft — WebRTC vs. HLS vs. LL-HLS 2026](https://www.forasoft.com/blog/article/webrtc-video-steaming-app-vs-hls)).
- **Speculation / Unverified Local Projections**:
  - Whether Discord's Activity proxy will add HTTP/3 `CONNECT` (`WebTransport`) passthrough for mapped origins in 2027 is unannounced; until verified in a live Discord Activity test harness, engineers must assume `WebTransport` will fail inside Discord's iframe sandbox and treat LL-HLS (with a WebSocket side-channel for low-latency overlays/chat) as the baseline.

## Architecture, History & Evolution

1. **Classic HLS -> LL-HLS on Cloudflare**: Classic HLS segmented video into `6–10s` `.ts`/fMP4 chunks, yielding `15–30s` latency. Low-Latency HLS (`LL-HLS`) introduced sub-second CMAF/fMP4 partial segments (`#EXT-X-PART`) and HTTP/2 blocking playlist reloads, dropping glass-to-glass delay to `2–5s` while retaining edge-CDN caching and automatic fallback to classic HLS for older players.
2. **Rise of Media over QUIC Transport (`MOQT`)**: `MOQT` (`draft-ietf-moq-transport`) combines CDN-friendly pub/sub relay fan-out (`PUBLISH_NAMESPACE`, `SUBSCRIBE`, `FETCH`) with QUIC's independent streams/datagrams (eliminating TCP head-of-line blocking) and browser `WebTransport`. Between `draft-07`, `draft-18`, and `draft-23`, the working group iterated rapidly on unified `SETUP`, `DYNAMIC_GROUPS`, `NEW_GROUP_REQUEST`, and CAT token authorization—making wire-version pinning mandatory until RFC stabilization.
3. **Discord Activity Sandbox Constraints**: Unlike standalone web apps, Discord Activities run inside an iframe behind Discord's reverse proxy (`*.discordsays.com`). Every fetch, XHR, and WebSocket call must be rewritten via `patchUrlMappings` to a mapped path so Discord's proxy terminates the client connection and forwards to the origin. Standard HTTP/2 GETs for `.m3u8` manifests and `.m4s` segments fit this model natively; raw UDP/QUIC `WebTransport` sessions do not traverse an HTTP/1.1–HTTP/2 reverse proxy transparently.

## Core Mechanics, Protocols & State Models

### End-to-End Pipeline Comparison for a 50+ Viewer LAN Bot

- **Path A (Recommended Today): LAN Bot -> Cloudflare Stream / R2 LL-HLS -> Discord Activity Proxy**
  1. LAN bot encodes H.264/AAC (or AV1/Opus where supported) via FFmpeg/GStreamer and pushes RTMPS/SRT/WHIP ingest to Cloudflare Stream (or writes CMAF LL-HLS segments to an origin fronted by Cloudflare CDN).
  2. Discord Developer Portal maps `/media/*` to the Cloudflare delivery hostname; the Activity frontend uses `hls.js` (with `lowLatencyMode: true` and custom `xhrSetup` / `fetchSetup` targeting `/media/...`) to pull `.m3u8` + partial `.m4s` chunks through Discord's proxy.
  3. Interactive bot controls, cursor overlays, or synchronized state travel over a mapped `/ws` WebSocket (sub-100ms), decoupling control latency from the `2–5s` video buffer.
- **Path B (Standalone Web / Native Client Future): LAN Bot -> `moq-pub` -> `moq-relay-ietf` -> `moq-js` (`WebTransport`)**
  1. LAN bot publishes fMP4 tracks via `moq-pub` over raw QUIC (`ALPN: moqt-18` or pinned `draft-23` once relays upgrade) to a Cloudflare/homelab `moq-relay-ietf` scope authenticated with a CAT token (`moq-cat-mint`).
  2. Subscribers outside the Discord iframe (browser via `WebTransport` + WebCodecs `moq-js`, or native Rust `moq-sub`) receive deduplicated subgroups/datagrams at `<500ms` latency with zero per-viewer SFU transcoding.

## Benchmarks, Latency & Protocol Matrix

| Criterion                          | Classic HLS (Cloudflare)           | LL-HLS (Cloudflare)                            | `MOQT` (`WebTransport`, `moq-rs`)                        | WebRTC SFU (e.g., `mediasoup`)         |
| :--------------------------------- | :--------------------------------- | :--------------------------------------------- | :------------------------------------------------------- | :------------------------------------- |
| **Glass-to-Glass Latency**         | `15–30s`                           | `2–5s` (`PART-HOLD-BACK >= 3`)                 | `<0.5–1.0s` (sub-second)                                 | `0.2–0.5s`                             |
| **Discord Activity Proxy Support** | Native via URL Mappings            | Native via URL Mappings (HTTP/2)               | Blocked / requires direct H3 `CONNECT`                   | Blocked / requires direct UDP/ICE/TURN |
| **50–500+ Viewer Fan-Out Cost**    | CDN-cached; negligible origin load | CDN-cached; ~`7.2k` req/hr/viewer (`1s` parts) | Relay deduplication; single uplink                       | ~`250` A/V viewers/core; SFU bandwidth |
| **Wire Stability (Dec 2026)**      | RFC 8216 (stable)                  | Mature Apple/CDN standard                      | Rapidly churning (`moq-rs` on `draft-18` vs. `draft-23`) | Mature W3C/IETF standard               |
| **Browser Codec / Player Stack**   | `hls.js` / native Safari           | `hls.js` LL-HLS / native Safari                | `WebTransport` + WebCodecs (`moq-js`)                    | Native `RTCPeerConnection`             |

_Source grounding_: [Fora Soft 2026](https://www.forasoft.com/blog/article/webrtc-video-steaming-app-vs-hls), [Discord Activities Networking](https://docs.discord.com/developers/activities/development-guides/networking), [`cloudflare/moq-rs`](https://github.com/cloudflare/moq-rs).

## Trade-Offs, Failure Modes & Mitigations

1. **Discord Proxy Blocking Direct `WebTransport` / UDP**: Attempting to open `new WebTransport("https://relay.example:4443/...")` inside a Discord Activity violates CSP and bypasses IP privacy. **Mitigation**: Default Discord Activity builds to Cloudflare LL-HLS over mapped HTTPS URLs; reserve `MOQT`/`WebTransport` for standalone browser or native `id`/`Super` viewers outside Discord's iframe.
2. **MOQT Draft Skew (`draft-18` vs. `draft-23`)**: Connecting a `draft-23` client to `cloudflare/moq-rs` (`moqt-18`) fails immediately at ALPN/SETUP handshake. **Mitigation**: Pin publisher, relay, and subscriber commits together in CI and expose the negotiated ALPN string in health checks.
3. **LL-HLS Request Amplification Through Discord Proxy**: Using `0.2s` parts generates `36,000` requests/hour per viewer (`1.8M` req/hr for 50 viewers), risking proxy rate-limiting. **Mitigation**: Keep LL-HLS part duration at `1.0s` (`~7,200` req/hr/viewer) and verify Discord proxy rate-limit headers under load.
4. **Multi-Relay Token Enforcement Gap in `moq-relay-ietf`**: Combining `--scope-config` CAT auth with `--api`/`--announce` clustering currently rejects peer relays ([`moq-relay-ietf` README](https://github.com/cloudflare/moq-rs/blob/main/moq-relay-ietf/README.md)). **Mitigation**: Run a single regional `moq-relay-ietf` instance for `<500` viewers or embed the relay library with explicit internal-peer tagging.

## Cross-Platform, Wasm & Android Implications

- **Web / Wasm**: LL-HLS works across desktop and mobile Discord webviews via `hls.js` + MSE (and native HLS on iOS Safari/Discord iOS), whereas `WebTransport` + WebCodecs still exhibits uneven support in embedded mobile webviews (especially iOS WKWebView).
- **Android**: Native Android clients can consume both LL-HLS (ExoPlayer/Media3) and raw QUIC `MOQT` (`moq-sub` compiled to `aarch64-linux-android` via Rust), bypassing browser sandbox limits entirely.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Super` & Discord Bot Activity**: Directly answers the streaming architecture for Drew's private `~50+` viewer LAN bot Discord Activity: ship **Cloudflare LL-HLS** (`1s` parts) + mapped WebSocket control channel inside Discord today, and keep `MOQT` (`moq-rs`) as an opt-in sub-second transport for standalone web/native viewers once `draft-23+` lands in `cloudflare/moq-rs`.
- **`Fleet`**: Homelab LAN capture/encoder nodes managed by `Fleet` can push a single hardware-encoded stream to Cloudflare edge without saturating residential uplink bandwidth for 50+ viewers.
- **`Roc`**: Spectator mode for `ROC Arcade` tournaments can broadcast deterministic replay renders via LL-HLS to Discord Activities or sub-second `MOQT` to standalone web dashboards.
- **`Launchpad`**: Can template both a `moq-relay-ietf` container (with `moq-cat-mint` token rotation) and an FFmpeg/GStreamer LL-HLS publisher for self-hosted streaming stacks.
- **`id`**: Keeps stream discovery manifests and access-controlled room metadata inside `id` documents while offloading high-bitrate video fan-out to Cloudflare CDN or `MOQT` relays.

## Verified Cross-Links

- [Media over QUIC (`MOQT` `draft-23`), `WebTransport` & Sub-Second CDN Streaming (2026)](media-over-quic-moqt-draft-23-webtransport-and-sub-second-cdn-streaming-2026.md)
- [HTTP/3, QUIC, `WebTransport` `draft-17` & `MOQT` `draft-23` Production (2026)](http3-quic-webtransport-draft17-and-moqt-draft23-production-2026.md)
- [Cloudflare `workerd` Runtime](cloudflare-workerd.md)
- [`iroh` 0.90 Blobs, `irpc` & `WebTransport` (2026)](iroh-090-blobs-irpc-webtransport-2026.md)

## Primary Citations

- [IETF Datatracker — `draft-ietf-moq-transport`](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)
- [GitHub — `cloudflare/moq-rs` (Rust IETF MoQT Implementation)](https://github.com/cloudflare/moq-rs)
- [GitHub — `cloudflare/moq-rs` `moq-relay-ietf/README.md`](https://github.com/cloudflare/moq-rs/blob/main/moq-relay-ietf/README.md)
- [Discord Developer Docs — Activities Networking & URL Mappings Proxy](https://docs.discord.com/developers/activities/development-guides/networking)
- [Fora Soft — WebRTC vs. HLS vs. LL-HLS in 2026: Latency, Cost, Scale](https://www.forasoft.com/blog/article/webrtc-video-steaming-app-vs-hls)
