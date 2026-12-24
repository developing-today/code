---
slug: moq-transport-draft23-webcodecs-streaming
title: "Media over QUIC Transport (MOQT draft-23) + WebCodecs for Low-Latency Edge Streaming"
category: protocols-standards
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - http3-webtransport-masque-multipath-quic-2026.md
---

# Media over QUIC Transport (`MOQT draft-23`) + WebCodecs for Low-Latency Edge Streaming

## Starter Summary

Built on [WebTransport / HTTP/3](http3-webtransport-masque-multipath-quic-2026.md), **Media over QUIC Transport (`MOQT`, `draft-23` as of Nov 2026)** aims to unify sub-second interactive streaming and CDN-scale fan-out without WebRTC's SDP/ICE complexity or HLS's multi-second segment latency.

## Key Questions for `r2` Promotion

1. **Cloudflare MoQ Relay Support**: Check current Cloudflare edge relay compatibility and browser WebTransport/WebCodecs support matrix for `50+` concurrent viewers (relevant to `discord_bot_streaming_activity`).
2. **Congestion & Frame-Drop Policy**: Compare `MOQT` per-group QUIC stream cancellation vs. WebRTC NACK/FEC under packet loss.

## Primary Citations

- [Fora Soft — WebTransport, WHIP & MoQ (Nov 23, 2026)](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)
