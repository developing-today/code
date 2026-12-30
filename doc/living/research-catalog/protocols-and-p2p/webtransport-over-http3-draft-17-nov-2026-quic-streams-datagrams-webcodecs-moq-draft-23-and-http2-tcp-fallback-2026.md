---
slug: webtransport-over-http3-draft-17-nov-2026-quic-streams-datagrams-webcodecs-moq-draft-23-and-http2-tcp-fallback-2026
title: "WebTransport over HTTP/3 (draft-ietf-webtrans-http3-17, Nov 2, 2026): Extended CONNECT Multiplexed Streams & Unreliable Datagrams, WebCodecs/MOQT draft-23 & HTTP/2 TCP Fallback"
category: protocols-and-p2p
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - webtransport-http3-datagrams-for-roc-arcade-and-discord-streaming.md
  - ggrs-and-wasm-deterministic-rollback-netcode-2025-2026-safe-rust-ggpo-state-checksums-and-byte-diff-desync-debugging-2026.md
---

# `WebTransport` over `HTTP/3` (`draft-ietf-webtrans-http3-17`, Nov 2, 2026): Extended `CONNECT` Multiplexed Streams & Unreliable Datagrams, `WebCodecs`/`MOQT` `draft-23` & `HTTP/2` TCP Fallback

## Summary

Updated to **`draft-ietf-webtrans-http3-17`** on **November 2, 2026** (co-authored by Meta, Apple, and Google; expires May 6, 2027) alongside **`HTTP/2` `draft-16`** and **Media over QUIC (`MOQT`) `draft-23`**, **`WebTransport over HTTP/3`** gives browser and native clients a clean, low-level **QUIC (`RFC 9000`)** transport over **`HTTP/3` (`RFC 9114`)**—offering multiplexed, head-of-line-blocking-free bidirectional/unidirectional streams (`0x54`) plus unreliable **`HTTP Datagrams` (`RFC 9297`)** without WebRTC's SDP, ICE, or mandatory codec negotiation.

## Architecture & Evolution

- **Wire Protocol (`draft-ietf-webtrans-http3-17`)**:
  - Sessions are established via an extended `CONNECT` stream (`:scheme=https`, mandatory `:authority` & `:path`, mandatory `Origin` header for browser clients) after the server advertises WebTransport support via an `HTTP/3` setting.
  - Supports **client- and server-initiated unidirectional streams** (type `0x54` + varint session ID), bidirectional streams, stream cancellation (`RESET_STREAM` / `STOP_SENDING` with app error codes), **`HTTP Datagrams`** (unretransmitted, ideal for game inputs and live video frames), `WT_MAX_DATA` / `WT_MAX_STREAMS` flow-control capsules, and optional **session pooling** over one QUIC connection.
- **2026 Transport Decision (`WebTransport` vs. `WebRTC` / `WHIP`)**:
  - Pair **`WebTransport` + `WebCodecs`** (raw H.264/HEVC/AV1/Opus) or **`MOQT` (`draft-23`)** when you control both client and edge server (e.g., custom media/game relays or AI inference edges).
  - Use **`WHIP` (`RFC 9725`) over `WebRTC`** when immediate universal browser ingest and built-in jitter buffers/NAT traversal are required today.

## Design Trade-Offs & Failure Modes

- **UDP-Blocked Corporate Firewalls (`HTTP/2` Fallback Loses Datagrams)**: When UDP is blocked, `WebTransport` can fall back to `HTTP/2` over TCP (`draft-16`), but **loses unreliable datagrams** and reintroduces TCP head-of-line blocking—always instrument fallback rates and retain a WebSocket or WebRTC relay path for degraded networks.

## Cross-Platform, Wasm & Android Implications

- Runs natively in modern browsers (pairing with Wasm clients) and Rust servers (`quinn`/`wtransport`), giving `ROC Arcade` and `id` one unified stream+datagram protocol across web and native.

## Concrete Relevance to `developing-today/code`

- **Browser Game & Media Pipe**: Evaluate **[`WebTransport` (`HTTP/3`) unreliable datagrams for `ROC Arcade` rollback netplay & private Discord Activity video streaming](webtransport-http3-datagrams-for-roc-arcade-and-discord-streaming.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `draft-ietf-webtrans-http3-17` (Nov 2, 2026; Frindell/Meta, Kinnear/Apple, Vasiliev/Google; expires May 6, 2027), extended `CONNECT` (`:scheme=https`, mandatory browser `Origin`), unidirectional stream type `0x54`, `HTTP Datagrams`, `WT_MAX_DATA`/`WT_MAX_STREAMS` capsules, `HTTP/2` `draft-16` TCP fallback losing unreliable datagrams, `MOQT` `draft-23`, and `WHIP` (`RFC 9725`) are verified directly from `datatracker.ietf.org` and `forasoft.com` (Nov 23, 2026).

## Primary Citations

- [IETF Datatracker — `draft-ietf-webtrans-http3-17`: WebTransport over `HTTP/3` (Nov 2, 2026)](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http3/)
- [ForaSoft — `WebTransport` vs. `WebRTC`, `WHIP` (`RFC 9725`) & `MOQT` (`draft-23`) in 2026 (Nov 23, 2026)](https://www.forasoft.com/learn/video-streaming/articles-streaming/webtransport-whip)
