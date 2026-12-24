---
slug: moq-rs-and-cloudflare-moq-relay-vs-hls-for-lan-streaming
title: "Comparing moq-rs + Cloudflare MoQ Relay vs. Cloudflare HLS for Sub-Second LAN & Discord Activity Streaming"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - media-over-quic-moqt-draft-23-webtransport-safari-264-and-cloudflare-relays-2026.md
---

# Comparing `moq-rs` + Cloudflare `MoQ` Relay vs. Cloudflare HLS for Sub-Second LAN & Discord Activity Streaming

## Starter Summary

Compares [`MOQT` (`draft-ietf-moq-transport-23`, `moq-rs`, Cloudflare `MoQ` relay + `WebTransport`/`WebCodecs`)](media-over-quic-moqt-draft-23-webtransport-safari-264-and-cloudflare-relays-2026.md) against `2–6 s` LL-HLS for streaming LAN bot video to `50+` viewers in a Discord Activity.

## Key Questions for `r2` Promotion

1. **Discord Activity CSP / `WebTransport`**: Verify whether Discord's embedded iframe CSP permits `WebTransport` to a Cloudflare `MoQ` relay.
2. **Draft Pinning**: Check which `draft-ietf-moq-transport` version Cloudflare's relay and `moq-rs` currently speak.

## Primary Citations

- [IETF Datatracker — `draft-ietf-moq-transport-23` (Nov 2, 2026)](https://datatracker.ietf.org/doc/draft-ietf-moq-transport/)
