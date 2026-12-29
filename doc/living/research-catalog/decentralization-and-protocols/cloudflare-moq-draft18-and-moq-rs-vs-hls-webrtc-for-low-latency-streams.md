---
title: "Cloudflare MoQ `draft-18` & `moq-rs` vs. HLS / WebRTC for Low-Latency Streams"
lane: "decentralization-and-protocols"
batch: "lane2-b051"
status: "r2"
date: "2026-12-29"
refs:
  - "#20785"
---

# Cloudflare MoQ `draft-18` & `moq-rs` vs. HLS / WebRTC for Low-Latency Streams

> **Status**: `r2` promoted research article (expanded from `r1` starter draft seeded by [Media over QUIC Transport (`MoQT` `draft-18`) and Cloudflare `moq-rs` Relays (2026)](./media-over-quic-moqt-draft18-and-cloudflare-moq-rs-relays-2026.md) and [Starter: WTransport Browser-to-Rust HTTP/3 Streams & Datagrams for `id`](./starter-wtransport-browser-to-rust-http3-streams-and-datagrams-for-id-2026.md)).

## Executive Assessment

Publishing a single LAN H.264/Opus stream via **`cloudflare/moq-rs` (`draft-18-dev`)** into **Cloudflare MoQ Relays** (free beta, 330+ cities) is now viable for 50+ concurrent browser viewers—including Safari—because **WebTransport reached Baseline 2026 in March 2026** (Safari 26.4+ and iOS 26.4+). However, primary-source review uncovers a **critical deployment constraint** for Open Question #2: **Cloudflare's hosted MoQ API limits each relay to at most 10 connection tokens (including its default pair)**. Minting a unique per-viewer token for 50+ Discord Activity viewers via the Cloudflare MoQ API will hard-fail at viewer #9; production fan-out must either rotate a small pool of short-TTL shared subscribe tokens or self-host `moq-relay-ietf` with Common Access Tokens (`moq-cat-mint` + `--scope-config`) until Cloudflare adds in-band **C4M / Privacy Pass** support.

---

## 1. Verified Primary-Source Facts

### 1.1 `cloudflare/moq-rs` (`draft-18-dev`) Protocol & Crate Architecture

Per [`cloudflare/moq-rs`](https://github.com/cloudflare/moq-rs) and [Cloudflare MoQ Feature Matrix](https://developers.cloudflare.com/moq/feature-matrix/) (updated 2026-11-15):

- **Wire draft & ALPN**: Targets `draft-ietf-moq-transport-18` (ALPN `moqt-18` for raw QUIC; HTTP/3 `moqt-18` application-protocol negotiation for WebTransport). Both peers must match the exact draft version (`draft-18-dev` branch until merged to `main`; `draft-16` and `draft-14` endpoints remain separate).
- **Workspace crates**: `moq-transport` (core media-agnostic MoQT library), `moq-native-ietf` (QUIC/TLS utilities), `moq-relay-ietf` (caching/deduplicating fan-out relay with `--scope-config` CAT policy support), `moq-api` (Redis-backed origin discovery), `moq-pub` (fMP4 publisher), `moq-sub` (fMP4 subscriber), `moq-catalog`, `moq-clock-ietf` (non-media smoke test), and `moq-cat-mint` (CLI for minting Common Access Tokens).
- **Supported `draft-18` workflows**: `SETUP`, `PUBLISH_NAMESPACE`, `SUBSCRIBE`, `SUBSCRIBE_NAMESPACE`, `SUBSCRIBE_TRACKS`, `TRACK_STATUS`, `PUBLISH` / `REQUEST_OK` / `PUBLISH_DONE`, `DYNAMIC_GROUPS` + `NEW_GROUP_REQUEST`, standalone & joining `FETCH` (forwarded to origin), WebTransport & raw QUIC, and both subgroup (stream) and datagram delivery.
- **Explicitly unsupported in `moq-rs` `draft-18`**: `REQUEST_UPDATE` parameters other than `NEW_GROUP_REQUEST` (including `FORWARD`), and Joining `FETCH` on a subscription created by `PUBLISH` (answered with `NOT_SUPPORTED`).

### 1.2 Cloudflare Hosted MoQ Relay API, Token Limits, and Pricing

Per [Cloudflare MoQ Docs](https://developers.cloudflare.com/moq/), [Use the MoQ API](https://developers.cloudflare.com/moq/use-the-api/) (updated 2026-11-15), and [Cloudflare MoQ Blog](https://blog.cloudflare.com/moq/):

- **Global footprint & state**: Runs on Cloudflare servers across **330+ cities**, using **Durable Objects** as the strongly consistent control plane to route `SUBSCRIBE` requests to the edge relay where a namespace was announced.
- **Endpoint format**: `https://draft-18.cloudflare.mediaoverquic.com/<RELAY_CONNECTION_TOKEN>`.
- **Token architecture & hard limit**:
  - Management API uses `Authorization: Bearer <CLOUDFLARE_API_TOKEN>` with `Account > MoQ > Edit` permission (distinct from Realtime permissions).
  - Creating a relay returns a `cloudflare_jwt` issuer with one publish+subscribe token and one subscribe-only token; secrets are shown once and never retrievable via list/get.
  - **Hard limit**: **Each relay supports at most 10 connection tokens (including its default pair)**, with a maximum expiration of 1 year. Because tokens are sent in the URL path, they appear in server access logs; Cloudflare recommends short expiration times and rotation until IETF **C4M** and **Privacy Pass for MoQ** mature.
- **Pricing**: Free during tech preview/beta at any scale; Cloudflare's blog states expected GA self-serve pricing of **\$0.05/GB outbound** and **\$0 inbound**.

### 1.3 Safari & Embedded WebView WebTransport Support (Baseline 2026)

Per [WebKit Interop 2026](https://webkit.org/blog/17818/announcing-interop-2026/), [MDN WebTransport](https://developer.mozilla.org/en-US/docs/Web/API/WebTransport) (updated 2026-11-13), and [Can I use `WebTransport`](https://caniuse.com/mdn-api_webtransport):

- **Baseline 2026 ("Newly available")**: Since **March 2026**, `WebTransport` works across all major browser engines—**Chrome 97+**, **Edge 97+**, **Firefox 114+**, **Safari 26.4+**, and **Safari on iOS 26.4+**.
- **Residual WebView & network gaps**: Older iOS (`< 26.4`) WKWebViews inside mobile apps (such as un-updated iOS Discord clients) lack WebTransport, and strict enterprise/school firewalls frequently block UDP port 443, forcing TCP fallback.

---

## 2. Vendor Claims vs. Unverified Benchmarks

- **Vendor claim (Cloudflare Blog)**: Sub-second glass-to-glass latency at global broadcast scale with subgroup prioritization (dropping higher-numbered enhancement subgroups under congestion while preserving Subgroup 0 base video) and descending group order for fast live-edge catch-up.
- **Unverified / Speculative**: Actual glass-to-glass latency, reconnect behavior across Wi-Fi/cellular handoffs, and Discord Activity CSP/iframe compatibility for `video-dev/moq-js` (`draft-18` branch) consuming `moq-pub` fMP4 output at 50+ concurrent tabs have **not** been benchmarked end-to-end in `developing-today/code`.

---

## 3. Answering Open Questions & Protocol Trade-Offs

### 3.1 MoQ `draft-18` vs. LL-HLS vs. WebRTC SFU (50+ Viewers from 1 LAN Publisher)

| Dimension                                                   | MoQ `draft-18` (Cloudflare Relay)                     | LL-HLS / HLS (Cloudflare Stream/R2)       | WebRTC SFU                               |
| ----------------------------------------------------------- | ----------------------------------------------------- | ----------------------------------------- | ---------------------------------------- |
| Typical glass-to-glass latency                              | Sub-second (~0.3–1.0 s)                               | 3–15 s (LL-HLS ~3 s, classic HLS 15–30 s) | < 0.5 s                                  |
| Browser & iOS WebView coverage                              | Baseline 2026 (Safari 26.4+/iOS 26.4+); needs UDP 443 | Universal (native iOS/Safari + TCP/HTTPS) | High, but complex ICE/TURN + SFU scaling |
| Publisher ingest -> 50+ fan-out                             | Single upstream `moq-pub` -> relay fan-out            | Single ingest -> CDN HTTP cache           | SFU re-encryption per subscriber         |
| Expected egress cost (50 viewers @ 2 Mbps for 1 hr ≈ 45 GB) | Free in beta; ~\$2.25/hr at GA (\$0.05/GB)            | ~\$0.50–\$2.00/hr depending on CDN        | Higher SFU compute + TURN relay cost     |

### 3.2 Solving Open Question #1: Discord Activity WebView & HLS Fallback

Implement a two-stage client bootstrap inside Discord Activity / ROC Arcade spectating:

1. Feature-detect `typeof WebTransport === "function"` and attempt a `draft-18` WebTransport handshake with a **2,000 ms timeout** (catching both iOS `< 26.4` WKWebView and UDP-443-blocked networks).
2. On feature absence or handshake timeout, fall back automatically to an **LL-HLS / HLS** playlist served over standard HTTPS (HTTP/2 TCP), keeping viewer playback unbroken at the cost of 3–6 s latency.

### 3.3 Solving Open Question #2: Working Around the 10-Token Relay Limit

Because Cloudflare's hosted MoQ relay caps connection tokens at **10 per relay**, a Worker **cannot** mint 1 token per viewer for 50+ viewers. Use one of two patterns:

- **Hosted Cloudflare Beta (Short-TTL Rotating Pool)**: Run a Cloudflare Worker + Cron that maintains **2 overlapping subscribe-only tokens** (e.g., 15-minute TTL, rotated every 7 minutes, revoking expired `jti`s—using only 3 of the 10 token slots including the publish token). Authenticate Discord Activity viewers via Discord OAuth in the Worker and return the current active subscribe token in-memory (never persisted in browser URLs).
- **Self-Hosted `moq-relay-ietf` (Per-Viewer Scope Control)**: When per-viewer revocation is required before Cloudflare ships C4M/Privacy Pass, run `moq-relay-ietf` with `--scope-config` and mint stateless per-viewer Common Access Tokens (CATs) using `moq-cat-mint`'s library format.

---

## 4. Concrete Relevance to Platform Architecture

- **ROC Arcade & Discord Activity**: Use `moq-pub` (`draft-18-dev`) + Cloudflare MoQ Relays for sub-second LAN spectating of ROC Arcade cabinets with automatic LL-HLS fallback for older iOS WebViews / UDP-blocked networks, and use the 2-slot rotating subscribe-token Worker pattern to stay within Cloudflare's 10-token relay cap.
- **`id`**: MoQT's media-agnostic pub/sub tracks (`moq-transport`, `moq-clock-ietf`) complement `WTransport` for low-latency ephemeral state fan-out (presence, live cursors, telemetry) where `id` does not need durable CRDT persistence.
- **Launchpad**: Package the Cloudflare Worker token-rotator and `moq-pub` LAN streamer via Nix/Wrangler; pin exact `draft-18-dev` commit SHAs across `moq-pub` and browser `moq-js` builds to prevent draft-mismatch breakages.
- **Super & Fleet**: For private Fleet/homelab streams where per-viewer access control matters more than 330-city global fan-out, deploy `moq-relay-ietf` on a Fleet edge node with CAT `--scope-config` verification.
- **Roc**: No direct compiler dependency; ROC Arcade Wasm cartridges remain decoupled from transport because the host shell captures framebuffer/audio and feeds `moq-pub`.
