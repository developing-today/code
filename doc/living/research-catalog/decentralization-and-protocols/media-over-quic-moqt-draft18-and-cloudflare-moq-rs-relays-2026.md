# Media over QUIC Transport (`MoQT` `draft-18`) and Cloudflare `moq-rs` Relays (2026)

- **Slug**: `media-over-quic-moqt-draft18-and-cloudflare-moq-rs-relays-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b051`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [WTransport 0.6–0.7.2: Rust WebTransport over HTTP/3](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
  - [HTTP/3 MASQUE (`RFC 9298`, `RFC 9484`) vs. Iroh 1.0 Relays](./http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026.md)
  - [Starter: Cloudflare MoQ `draft-18` & `moq-rs` vs. HLS/WebRTC for Low-Latency Streams](./cloudflare-moq-draft18-and-moq-rs-vs-hls-webrtc-for-low-latency-streams.md)

## Executive Summary

**Media over QUIC Transport (`MoQT`)** is an IETF working-group protocol that unifies **sub-second live media delivery** and **CDN-scale fan-out** over QUIC and WebTransport — bridging the historic gap between high-latency HLS/DASH (CDN-friendly, multi-second lag) and low-latency WebRTC (sub-second, expensive stateful SFU fan-out). As of **November 2026**, **Cloudflare MoQ Relays** are live in **free beta** via the Cloudflare dashboard and API, recommending **`draft-18`** of MoQT alongside Cloudflare's open-source Rust implementation **`cloudflare/moq-rs`** ([Cloudflare MoQ Docs](https://developers.cloudflare.com/moq/), [cloudflare/moq-rs GitHub](https://github.com/cloudflare/moq-rs)).

## Architecture & Protocol Model

### MoQT Publish-Subscribe Over QUIC (Verified)

- **Tracks, Groups & Objects**: Rather than forcing all media through one head-of-line-blocked TCP stream (HLS/RTMP) or bespoke RTP/SRTP/ICE peer graphs (WebRTC), MoQT organizes media (and arbitrary real-time telemetry/state streams) into **namespaces -> tracks -> groups (e.g., GOPs/keyframes) -> objects**, mapped onto independent QUIC streams or QUIC datagrams with publisher/subscriber priority and drop-old-group semantics under congestion.
- **Stateless Relay Fan-Out**: Publishers push a single stream to a MoQ relay network (such as Cloudflare's global edge); relays cache recent groups and fan out to thousands of subscribers over native QUIC or browser **WebTransport** without decoding media payloads.
- **Draft Versioning & Compatibility (Verified, Nov 15, 2026)**:
  - Cloudflare recommends **`draft-18`** for new deployments while maintaining **`draft-16`** and **`draft-14`** endpoints for existing clients.
  - Critically, **draft versions are not wire-compatible**: switching endpoints alone will not upgrade a `draft-16` client; open-source `cloudflare/moq-rs` users must build from the **`draft-18-dev`** branch for `draft-18` relays ([Cloudflare MoQ Docs](https://developers.cloudflare.com/moq/)).
- **Authentication Roadmap (Verified)**: Currently, clients authenticate to Cloudflare MoQ relays by passing an API-minted connection token (with configurable expiration) in the **URL path**. The IETF MoQ working group is standardizing in-band authentication via **C4M** and **Privacy Pass for MoQ** to eliminate URL token exposure, which Cloudflare plans to adopt as the specs mature.

## Design Trade-Offs & Failure Modes

| Dimension                  | MoQT (`draft-18` / Cloudflare Relays)                       | Cloudflare HLS (LL-HLS)              | WebRTC (SFU)                    |
| -------------------------- | ----------------------------------------------------------- | ------------------------------------ | ------------------------------- |
| **Glass-to-Glass Latency** | Sub-second (~200–800 ms target)                             | ~2–8 seconds (segment/part overhead) | Sub-second (~100–400 ms)        |
| **Fan-Out Scaling**        | CDN-style relay tree (50 to 50,000+ viewers)                | Massive HTTP CDN caching             | Expensive stateful SFU per room |
| **Browser Support**        | Via **WebTransport** (Chrome/Edge/Firefox; Safari maturing) | Universal (`<video>` / `hls.js`)     | Universal (built-in)            |
| **Spec & Wire Stability**  | Pre-RFC (`draft-18`; breaking wire changes between drafts)  | Mature RFC 8216                      | Mature W3C/IETF RFCs            |
| **Pricing (Dec 2026)**     | Free during Cloudflare beta                                 | Standard Stream/R2 egress            | SFU bandwidth / Calls pricing   |

- **Failure Modes & Operational Risks**:
  1. _Pre-RFC Wire Churn_: Because MoQT is still iterating (`draft-14 -> 16 -> 18`), clients and relays must be upgraded in lockstep; never ship un-updatable embedded clients against a draft endpoint without a versioned fallback.
  2. _URL Token Exposure_: Passing relay tokens in the URL path risks leaking credentials into browser history, proxy logs, or crash reports until C4M / Privacy Pass in-band auth lands — use short-TTL API-minted tokens.
  3. _WebTransport / UDP Blocking_: Corporate firewalls blocking UDP/443 force WebTransport fallback or connection failure; keep an HLS fallback path for locked-down networks.

## Cross-Platform / Wasm / Android & Relevance to `developing-today/code`

- **Rust Ecosystem (`cloudflare/moq-rs`)**: Native Rust MoQT client/publisher tooling fits cleanly into our Rust + Nix + Cloudflare stack for live video, audio, or high-frequency telemetry pub-sub.
- **LAN-to-Browser Streaming (e.g., Discord Activity / 50+ Viewers)**: For streaming a single LAN video/audio source to 50+ browser viewers without WebRTC SFU complexity or multi-second HLS lag, **Cloudflare MoQ Relays (`draft-18`) + `moq-rs` publisher** is a direct, free-in-beta upgrade over HLS — with HLS retained as a universal fallback for Safari/UDP-blocked clients.
- **ROC Arcade Spectating**: MoQT's track/group pub-sub model also fits live low-latency **spectator feeds** (input-log or video tracks) for ROC Arcade tournaments without building a custom fan-out server.

## Primary Citations

1. [Cloudflare MoQ Documentation Overview (Updated Nov 15, 2026)](https://developers.cloudflare.com/moq/) — `draft-18` recommendation, `draft-16`/`draft-14` endpoints, free beta relays, `draft-18-dev` branch requirement, URL-path tokens, C4M and Privacy Pass roadmap.
2. [GitHub — cloudflare/moq-rs](https://github.com/cloudflare/moq-rs) — Open-source Rust implementation of IETF MoQ Transport (`MoQT`).
