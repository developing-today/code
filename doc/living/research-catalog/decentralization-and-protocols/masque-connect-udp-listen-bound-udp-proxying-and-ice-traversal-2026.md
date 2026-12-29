# MASQUE `CONNECT-UDP-Listen` (`draft-ietf-masque-connect-udp-listen`): Bound UDP Proxying, Compression Capsules & ICE/P2P Traversal (2026)

- **Slug**: `masque-connect-udp-listen-bound-udp-proxying-and-ice-traversal-2026`
- **Category**: HTTP/3 Proxying, NAT Traversal & Multi-Peer UDP Relays
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [MASQUE `Connect-UDP-Bind` Firewalling & DPLPMTUD Prototype for `id` Starter](./masque-connect-udp-bind-firewall-and-dplpmtud-for-id-starter.md)
  - [Quinn (`quinn-rs`) QUIC Protocol Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
  - [wtransport 0.6–0.7.2 Rust WebTransport over HTTP/3](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Unextended **RFC 9298 (`CONNECT-UDP`)** binds a single HTTP/3 tunnel to one fixed target `host:port`, making it unusable for **WebRTC ICE** or P2P hole-punching protocols that must exchange UDP packets with multiple remote peers from a single stable public IP/port ([Proxying Bound UDP in HTTP — draft-ietf-masque-connect-udp-listen-10](https://www.ietf.org/archive/id/draft-ietf-masque-connect-udp-listen-10.html), [IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/10/)). **`draft-ietf-masque-connect-udp-listen`** (Standards Track, Secdir-reviewed in **June 2026**) solves this by adding a bound-socket negotiation (`Connect-UDP-Bind: ?1`) and returning the proxy's bound public `ip:port` tuples via `Proxy-Public-Address`, effectively positioning standard HTTP/3 proxies as a **STUN/TURN replacement** ([IETF Secdir Review History](https://datatracker.ietf.org/group/secdir/requestshistory/?reviewer_email=yaroslavros@gmail.com&since=1y)).

## 2. Wire Mechanics & Capsule Controls

| Mechanism                                   | Protocol Detail                                                                                                                                                                                                              | Operational Behavior                                                                                                                                                                             |
| ------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`Connect-UDP-Bind: ?1` Header**           | Boolean Structured Field (`RFC 8941`) sent by client and echoed by proxy to confirm bound UDP mode                                                                                                                           | Setting `target_host` and `target_port` to percent-encoded `*` (`0x2A`) requests bound mode with **no fallback** to single-target `CONNECT-UDP`; naming a valid target permits graceful fallback |
| **`Proxy-Public-Address` Response Header**  | Structured Field List of `ip:port` strings bound by the proxy for this request                                                                                                                                               | Gives ICE/P2P clients a stable external candidate address across all peers on one HTTP/3 stream                                                                                                  |
| **Uncompressed vs. Compressed Contexts**    | `COMPRESSION_ASSIGN` capsule registers either an uncompressed context (`IP Version = 0`, client-only) or a Context ID mapped to a 32-bit IPv4 / 128-bit IPv6 + 16-bit UDP port (`COMPRESSION_CLOSE` = `0x13` rejects/closes) | Avoids repeating 6–18 byte target headers on every datagram for high-rate peer flows                                                                                                             |
| **Client-Controlled Firewalling (Sec 8.1)** | Closing (or never opening) the uncompressed context (`IP Version = 0`) drops datagrams from unknown senders                                                                                                                  | Lets the proxy act as an explicit allowlist firewall against unsolicited UDP floods                                                                                                              |

## 3. Failure Modes & Operational Caveats

- **DPLPMTUD Disruption (Section 10)**: Moving a peer flow between an uncompressed context (carrying per-datagram IP+port overhead) and a compressed Context ID changes the effective payload MTU mid-session, which can confuse **Datagram Packetization Layer PMTU Discovery (`DPLPMTUD`)** between client and target ([draft-ietf-masque-connect-udp-listen-10](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/10/)).
- **Proxy State Exhaustion**: Because each bound request holds a live OS UDP socket + Context ID map on the proxy, operators must bound active contexts per stream (the spec requires aborting the request stream when limits are exceeded).
- **Browser Availability**: Native Rust/Android/desktop clients can adopt `Connect-UDP-Bind` directly over `quinn`/`quiche`, whereas browsers still gate UDP relaying behind WebRTC/WebTransport APIs.

## 4. Concrete Relevance to `developing-today/code`

- **`id` & `fleet` STUN/TURN Replacement**: Instead of operating separate TURN servers alongside HTTP/3 edges, `fleet` and `id` native nodes can negotiate a single bound `Connect-UDP-Bind` session over `UDP/443`, close the uncompressed context to firewall unsolicited traffic, and register compressed Context IDs for known mesh peers.

## 5. Primary Citations

- [Proxying Bound UDP in HTTP (`draft-ietf-masque-connect-udp-listen-10`) — IETF HTML](https://www.ietf.org/archive/id/draft-ietf-masque-connect-udp-listen-10.html)
- [IETF Datatracker — `draft-ietf-masque-connect-udp-listen-10`](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/10/)
- [IETF Secdir Review History (`2026-06-21` Accepted)](https://datatracker.ietf.org/group/secdir/requestshistory/?reviewer_email=yaroslavros@gmail.com&since=1y)
