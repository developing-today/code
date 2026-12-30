---
created: 2026-12-23
last-modified: 2026-12-23
revision: 1
---

# QUIC & MASQUE Relays (HTTP/3 CONNECT-UDP)

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `protocol-standard`
- **Tracking Issue(s):** `#29321, #28659, #13926, #27692`
- **Related Entries:** [`webtransport-webrtc.md`](webtransport-webrtc.md), [`iroh.md`](../software-tools/iroh.md), [`multi-transport-carriers.md`](../topics-concepts/multi-transport-carriers.md)
- **Last Updated:** `2026-12-23`

## 1. Overview

MASQUE (Multiplexed Application Substrate over QUIC Encryption, RFC 9297 / RFC 9298 / RFC 9484) provides standardized HTTP/3-based proxying for UDP datagrams (`CONNECT-UDP`) and IP packets (`CONNECT-IP`), enabling low-latency traffic to traverse strict firewalls and corporate NATs where raw UDP or peer-to-peer hole-punching is blocked.

## 2. Architecture / Mechanics / Specification

- **HTTP Datagrams (RFC 9297):** Associates QUIC DATAGRAM frames with HTTP/3 request streams via `Quarter Stream ID` framing and Capsule Protocol negotiation for reliable control metadata.
- **CONNECT-UDP (RFC 9298):** Establishes a tunneled UDP flow to a target `host:port` using a URI template (e.g., `/.well-known/masque/udp/{target_host}/{target_port}/`), preserving datagram boundaries without TCP head-of-line blocking.
- **CONNECT-IP (RFC 9484):** Extends the pattern to L3 IP packet forwarding with route/address capsules for VPN/overlay carriers.

## 3. State of the Art & Prior Art

- **Deployment:** Used in Apple iCloud Private Relay, Cloudflare WARP/Zero Trust proxies, and emerging browser privacy proxies; integrates with HTTP/3 edge PoPs already terminating TLS 1.3 on port 443.
- **Comparison vs TURN / `iroh-relay`:** TURN (RFC 8656) requires dedicated STUN/TURN allocation state and non-HTTP signaling; `iroh-relay` tunnels DERP-style framed packets over HTTPS/WebSocket. MASQUE reuses standard HTTP/3 auth, congestion control, and multiplexing at the cost of outer QUIC header overhead and MTU shrinking.
- **Limitations:** Double-QUIC congestion-control interaction when running QUIC inside `CONNECT-UDP`, and incomplete browser exposure outside privileged/proxy contexts compared to WebTransport.

## 4. Related Entities for Recursive Discovery

- `webtransport-proxy-bridging` — bridging browser WebTransport clients onto backend QUIC/`iroh` relays via HTTP Datagrams.
- `mtu-path-discovery-quic` — DPLPMTUD tuning for nested QUIC/MASQUE datagrams in real-time worlds.

## Supplemental: Relevance to `developing-today/code`

Relevant to multi-transport asymmetric relay routing (`#13926`, `#13929`), `iroh-relay` fallback paths (`pkgs/id/contract/iroh-relay-ping-hosts.v1.json`), and latency-budget analysis for real-time Super worlds (`#27692`, `#28444`).

## Change log

- r1 (2026-12-23): Starter draft created during Pass 3 recursive exploration under `#29321` / `#28659` (pending dedicated research run).
