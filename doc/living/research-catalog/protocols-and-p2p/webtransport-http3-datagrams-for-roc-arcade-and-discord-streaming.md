---
slug: webtransport-http3-datagrams-for-roc-arcade-and-discord-streaming
title: "Evaluating WebTransport (HTTP/3) Unreliable Datagrams for ROC Arcade Netplay & Low-Latency Streaming"
category: protocols-and-p2p
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - webtransport-over-http3-draft-17-nov-2026-quic-streams-datagrams-webcodecs-moq-draft-23-and-http2-tcp-fallback-2026.md
---

# Evaluating `WebTransport` (`HTTP/3`) Unreliable Datagrams for `ROC Arcade` Netplay & Low-Latency Streaming

## Starter Summary

Applies [`WebTransport over HTTP/3` (`draft-17`), `WebCodecs`/`MOQT`, and `HTTP/2` fallback trade-offs](webtransport-over-http3-draft-17-nov-2026-quic-streams-datagrams-webcodecs-moq-draft-23-and-http2-tcp-fallback-2026.md) to browser `ROC Arcade` rollback netplay and low-latency streaming.

## Key Questions for `r2` Promotion

1. **Cloudflare Edge Support**: Verify Cloudflare Workers/Edge `WebTransport` and `MOQT` pass-through limits vs. Cloudflare HLS.
2. **TCP Fallback Telemetry**: Define graceful degradation from QUIC datagrams to WebSocket when UDP is blocked.

## Primary Citations

- [IETF Datatracker — `draft-ietf-webtrans-http3-17`](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http3/)
