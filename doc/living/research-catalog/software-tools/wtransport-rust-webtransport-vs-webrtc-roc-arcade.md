---
slug: wtransport-rust-webtransport-vs-webrtc-roc-arcade
title: "Comparing Rust wtransport (WebTransport/HTTP3) vs. Matchbox WebRTC for Browser Arcade & id Sync"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - webtransport-http3-baseline-2026-reverse-proxy-bottleneck.md
---

# Comparing Rust `wtransport` (`WebTransport`/HTTP3) vs. `Matchbox` WebRTC for Browser Arcade & `id` Sync

## Starter Summary

Contrasts [Baseline 2026 `WebTransport` (`wtransport`)](webtransport-http3-baseline-2026-reverse-proxy-bottleneck.md) against `Matchbox` WebRTC DataChannels for client-server vs. peer-to-peer browser networking in `#28437` ROC Arcade and `id`.

## Key Questions for `r2` Promotion

1. **Direct Termination Topology**: Design a TLS/UDP-443 termination setup for `wtransport` that bypasses Nginx while providing WebSocket fallback.
2. **Datagram MTU & Congestion**: Benchmark `RFC 9297` HTTP Datagrams for 60 Hz arcade input/state packets.

## Primary Citations

- [MDN Web Docs — `WebTransport` API](https://developer.mozilla.org/en-US/docs/Web/API/WebTransport_API)
