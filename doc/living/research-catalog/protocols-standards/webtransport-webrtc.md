---
created: 2026-12-20
last-modified: 2026-12-20
revision: 1
---

# WebTransport vs WebRTC Data Channels

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#28664, #28659, #27692, #28444`
- **Related Entries:** [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md), [`iroh.md`](../software-tools/iroh.md), [`cloudflare-workerd.md`](../software-tools/cloudflare-workerd.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

WebTransport (over HTTP/3 and QUIC) and WebRTC Data Channels (over SCTP/DTLS/ICE) are the two primary browser-capable transports offering low-latency unreliable datagrams alongside reliable ordered streams without TCP head-of-line blocking.

## 2. Architecture / Mechanics / Specification

- **WebTransport:** Built directly on HTTP/3 / QUIC, supports multiplexed bidirectional/unidirectional streams plus unreliable datagrams (`WebTransportDatagramDuplexStream`), TLS 1.3 handshake via server certificate or pinned `serverCertificateHashes` (14-day max).
- **WebRTC Data Channels:** Built on SCTP encapsulated in DTLS over ICE (STUN/TURN), supports true peer-to-peer NAT traversal with configurable `ordered` and `maxRetransmits` / `maxPacketLifeTime` semantics.
- **Interop Constraints:** WebTransport is client-server only (no browser-to-browser P2P); WebRTC requires signaling + TURN relay fallback for symmetric NATs.

## 3. State of the Art & Prior Art

- **Cloudflare / Edge:** HTTP/3 terminates cleanly at edge PoPs, whereas WebRTC requires STUN/TURN infrastructure (e.g., Cloudflare Calls/TURN) or signaling brokers.
- **Fallback Ladder:** Unreliable datagrams → reliable WebTransport/WebRTC streams → WebSockets over TLS → HTTP long-poll/SSE.
- **Limitations:** Safari/older corporate proxies sometimes block UDP 443; pinned cert rotation adds ops overhead for self-hosted nodes.

## 4. Related Entities for Recursive Discovery

- `quic-masque-relays` (queued Pass 2 discovery) — HTTP/3 CONNECT-UDP / MASQUE relay proxying when raw UDP is blocked.
- `ecs-archetype-rollback` (queued Pass 2 discovery) — state synchronization paired with unreliable input datagrams.

## Supplemental: Relevance to `developing-today/code`

Tracks real-time world transport evaluation toward the `10 ms` same-metro room latency tier (`#27692`, `#28444`) and multi-transport carrier routing (`#13926`). See `pkgs/id-explorer/super/` (`room-batch.json` shows `96g all burst p95 = 234.257 ms` over WebSocket batching) and `doc/2026-12-12T07-07-14Z_design_browser_ticket_preflight/`.

## Change log

- r1 (2026-12-20): Starter draft created during Wave 5 recursive exploration Pass 1 (pending dedicated research run).
