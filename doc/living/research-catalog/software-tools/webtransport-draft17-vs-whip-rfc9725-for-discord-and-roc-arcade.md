---
slug: webtransport-draft17-vs-whip-rfc9725-for-discord-and-roc-arcade
title: "WebTransport (draft-17) vs. WHIP (RFC 9725) + UDP-Blocked Fallback for ROC Arcade & Streaming"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - http3-quic-webtransport-draft17-and-moqt-draft23-production-2026.md
---

# `WebTransport` (`draft-17`) vs. `WHIP` (`RFC 9725`) + UDP-Blocked Fallback for `ROC Arcade` & Streaming

## Starter Summary

Applies [late-2026 `WebTransport` (`draft-17`), `MOQT` (`draft-23`), and `WHIP` (`RFC 9725`) guidance](http3-quic-webtransport-draft17-and-moqt-draft23-production-2026.md) to `#28437` ROC Arcade browser netplay and LAN-to-Cloudflare streaming.

## Key Questions for `r2` Promotion

1. **Datagram Fallback Telemetry**: Design a WebSocket fallback and measure UDP-blocked session share.
2. **`0-RTT` Policy**: Enforce strict idempotency or disable `0-RTT` on state-mutating endpoints.

## Primary Citations

- [Fora Soft — `WebTransport` vs. `WHIP` (`RFC 9725`) & `MoQ` (Nov 23, 2026)](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)
