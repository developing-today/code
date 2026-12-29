---
slug: webtransport-and-moq-cloudflare-relay-for-low-latency-streaming
title: "Evaluating WebTransport + Media over QUIC (MoQ) Cloudflare Relays vs. LL-HLS for Low-Latency Streaming"
category: protocols-and-sync
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - webtransport-safari-26-4-and-media-over-quic-moq-draft-17-2026-cloudflare-relays-and-webcodecs-2026.md
---

# Evaluating `WebTransport` + `Media over QUIC` (`MoQ`) Cloudflare Relays vs. `LL-HLS` for Low-Latency Streaming

## Starter Summary

Compares [`WebTransport` (now supported in Safari/iOS 26.4) + `MoQ` (`draft-ietf-moq-transport-17`) Cloudflare relays](webtransport-safari-26-4-and-media-over-quic-moq-draft-17-2026-cloudflare-relays-and-webcodecs-2026.md) against Cloudflare LL-HLS for 50+ concurrent browser viewers (including Discord Activity embeds).

## Key Questions for `r2` Promotion

1. **CSP & Discord Activity Proxy**: Verify whether Discord Activity iframe CSP/proxy permits `WebTransport` (`UDP/QUIC`) or requires HTTP/2 fallback.
2. **Ingress & Codec Pipeline**: Benchmark `moq-rs` LAN publisher -> Cloudflare MoQ relay -> `WebCodecs` browser playback latency.

## Primary Citations

- [DEV Community — Media over QUIC in 2026](https://dev.to/masonwritescode/media-over-quic-in-2026-a-hands-on-intro-for-web-devs-ddh)
