---
slug: ietf-webtransport-over-http3-draft-17-nov-2026-multiplexed-streams-http-datagrams-wt-protocol-negotiation-and-pooling-2026
title: "IETF WebTransport over HTTP/3 (draft-ietf-webtrans-http3-17, Nov 2, 2026): Multiplexed Streams, Unreliable HTTP Datagrams, WT-Protocol Negotiation & Session Pooling"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - webtransport-http3-datagrams-for-roc-arcade-and-id-browser-peers.md
  - p2panda-2026-modular-rust-local-first-stack-over-iroh-actor-supervision-confidential-discovery-group-encryption-and-auth-2026.md
---

# IETF `WebTransport over HTTP/3` (`draft-ietf-webtrans-http3-17`, Nov 2, 2026): Multiplexed Streams, Unreliable HTTP Datagrams, `WT-Protocol` Negotiation & Session Pooling

## Summary

**`draft-ietf-webtrans-http3-17`** (published **November 2, 2026** by Meta, Apple, and Google editors; Standards Track, expires May 6, 2027) defines the mature HTTP/3 (`RFC 9114`) + QUIC (`RFC 9000`) binding for **WebTransport**: giving browsers and native clients **multiplexed bidirectional/unidirectional streams without head-of-line blocking**, **unreliable non-retransmitted HTTP Datagrams**, optional **`WT-Protocol`** subprotocol negotiation, per-session **`WT_MAX_DATA`/`WT_MAX_STREAMS`** capsule flow control, and optional **connection pooling** over standard HTTPS ports.

## Architecture & Wire Mechanics

- **Session Establishment (`CONNECT`)**:
  - Server advertises WebTransport via an HTTP/3 `SETTINGS` parameter; client opens an extended `CONNECT` stream (`:scheme` MUST be `https`; `:authority` and `:path` required; browsers MUST include `Origin` per `RFC 6454`).
  - Optional subprotocol negotiation uses `WT-Available-Protocols` (List of Strings) and `WT-Protocol` (String Item).
  - Closing the `CONNECT` stream cleanly terminates the entire WebTransport session.
- **Streams, Datagrams & Early Data**:
  - **Unidirectional Streams**: HTTP/3 stream type **`0x54`**, followed by varint Session ID and payload; resetting a stream stops retransmission of lost bytes (partial reliability).
  - **Unreliable Datagrams**: Carried unmodified inside HTTP Datagrams (`HTTP-DATAGRAM`)—ideal for real-time game inputs, rollback frames, and media telemetry.
  - **Early Streams/Datagrams**: Endpoints can send streams and datagrams _before_ the `2xx` `CONNECT` response arrives, resending on a new stream if rejected.
- **Flow Control & Pooling**:
  - Per-session flow control uses `WT_MAX_DATA` and `WT_MAX_STREAMS` capsules (mirroring QUIC `RFC 9000`).
  - Servers that disallow pooling respond with an HTTP rate-limit quota of `"1"` (`I-D.ietf-httpapi-ratelimit-headers`).

## Design Trade-Offs & Failure Modes

- **UDP Blocking & Fallback**: Enterprise firewalls blocking UDP/443 still require an HTTP/2 or WebSocket fallback path.
- **Intermediary Burden**: Reverse proxies terminating HTTP/3 must act as both WebTransport server and upstream client, preserving `Origin` and capsule flow control.

## Cross-Platform, Wasm & Android Implications

- Apple's active co-authorship alongside Meta and Google on `draft-17` positions WebTransport as the long-term browser successor to WebSockets + WebRTC data channels for Wasm apps (**`ROC Arcade`**, **`id`** web peers, and **`Fleet`** edge relays).

## Concrete Relevance to `developing-today/code`

- **Browser Real-Time Transport**: Design **[a `WebTransport over HTTP/3` (`draft-17`) datagram + stream relay for `ROC Arcade` rollback netplay & `id` browser peers](webtransport-http3-datagrams-for-roc-arcade-and-id-browser-peers.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `draft-ietf-webtrans-http3-17` (Nov 2, 2026; Meta/Apple/Google authors; expires May 6, 2027), `:scheme` `https` + browser `Origin` requirement, `WT-Available-Protocols`/`WT-Protocol`, unidirectional stream type `0x54`, HTTP Datagrams, early pre-`2xx` streams/datagrams, `WT_MAX_DATA`/`WT_MAX_STREAMS` capsules, and pooling quota `"1"` are verified directly from `datatracker.ietf.org/doc/draft-ietf-webtrans-http3/`.

## Primary Citations

- [IETF Datatracker — `draft-ietf-webtrans-http3-17`: WebTransport over HTTP/3 (Nov 2, 2026)](https://datatracker.ietf.org/doc/draft-ietf-webtrans-http3/)
