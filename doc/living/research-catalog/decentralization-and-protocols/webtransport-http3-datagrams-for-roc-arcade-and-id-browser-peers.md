---
slug: webtransport-http3-datagrams-for-roc-arcade-and-id-browser-peers
title: "Designing a WebTransport over HTTP/3 (draft-17) Datagram & Stream Relay for ROC Arcade & id"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - ietf-webtransport-over-http3-draft-17-nov-2026-multiplexed-streams-http-datagrams-wt-protocol-negotiation-and-pooling-2026.md
---

# Designing a `WebTransport over HTTP/3` (`draft-17`) Datagram & Stream Relay for `ROC Arcade` & `id`

## Starter Summary

Applies [IETF `WebTransport over HTTP/3` (`draft-ietf-webtrans-http3-17`, Nov 2, 2026)](ietf-webtransport-over-http3-draft-17-nov-2026-multiplexed-streams-http-datagrams-wt-protocol-negotiation-and-pooling-2026.md) to browser-based `ROC Arcade` rollback netplay (`GGRS`) and `id` edge relays.

## Key Questions for `r2` Promotion

1. **Rust Server Stack**: Benchmark `wtransport` / `h3-webtransport` datagram RTT vs. WebRTC (`Matchbox`) on Cloudflare / `Fleet` nodes.
2. **UDP Fallback**: Define automatic WebSocket fallback when corporate firewalls drop UDP/443.

## Primary Citations

- [IETF Datatracker — `draft-ietf-webtrans-http3-17`](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http3/)
