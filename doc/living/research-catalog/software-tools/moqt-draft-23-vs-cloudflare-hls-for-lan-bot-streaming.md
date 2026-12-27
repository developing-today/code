---
slug: moqt-draft-23-vs-cloudflare-hls-for-lan-bot-streaming
title: "Evaluating MOQT draft-23 (WebTransport) vs. Cloudflare HLS for Low-Latency LAN-to-Discord Activity Streaming"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - media-over-quic-moqt-draft-23-webtransport-and-sub-second-cdn-streaming-2026.md
---

# Evaluating `MOQT draft-23` (`WebTransport`) vs. Cloudflare HLS for Low-Latency LAN-to-Discord Activity Streaming

## Starter Summary

Applies [`MOQT` (`draft-ietf-moq-transport-23`) latency and audience thresholds](media-over-quic-moqt-draft-23-webtransport-and-sub-second-cdn-streaming-2026.md) to evaluate whether sub-second `WebTransport`/MoQ beats Cloudflare HLS for ~50+ viewer LAN bot video streams inside a private Discord Activity.

## Key Questions for `r2` Promotion

1. **Discord Activity Sandbox**: Verify `WebTransport` CSP/sandbox permissions inside Discord Activities vs. standard HLS/LL-HLS.
2. **Draft Pinning**: Check Cloudflare's `moq-rs` / edge relay draft revision compatibility with `draft-23`.

## Primary Citations

- [IETF Datatracker — `draft-ietf-moq-transport-23` (Nov 2, 2026)](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)
