# HTTP/3 MASQUE (`RFC 9298`, `RFC 9484`, `draft-ietf-masque-quic-proxy-09`) vs. Iroh 1.0 Relays (2026)

- **Slug**: `http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b051`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Iroh 1.0 (June 2026): Wire/API Stability, QNT NAT Traversal & Modular Protocols](./iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md)
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)
  - [WTransport 0.6–0.7.2: Rust WebTransport over HTTP/3](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
  - [Starter: MASQUE CONNECT-UDP & QUIC-Proxy vs. Iroh Relays for Fleet & Homelab](./masque-connect-udp-and-quic-proxy-vs-iroh-relays-for-fleet-and-homelab.md)

## Executive Summary

**MASQUE** (Multiplexed Application Substrate over QUIC Encryption) has quietly become the standard IETF mechanism for tunneling UDP, QUIC, and arbitrary IP packets inside ordinary **HTTP/3 on port 443** — powering Apple iCloud Private Relay, Cloudflare/Zscaler/Netskope enterprise gateways, and next-generation censorship-resistant VPNs after OpenVPN's 2026 retirement at major providers ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/), [RFC 9484](https://www.rfc-editor.org/info/rfc9484/), [MASQUE Proxying Explained](https://havenmessenger.com/blog/posts/masque-proxying-explained/), [How VPNs Really Work in 2026](https://medium.com/@danielabsi/how-vpns-really-work-in-2026-protocols-leaks-ownership-and-the-lies-in-the-marketing-1ea2ff34564f)). Meanwhile, **`draft-ietf-masque-quic-proxy-09`** (July 2026) eliminates double-encryption overhead for proxied QUIC short-header packets ([IETF Datatracker](https://datatracker.ietf.org/doc/html/draft-ietf-masque-quic-proxy-09)). Understanding where MASQUE overlaps — and where it diverges from — **Iroh 1.0's public-key QUIC relays** is essential for **Fleet**, **id**, and **homelab** NAT traversal.

## Architecture & Standards

### Core MASQUE RFCs & 2026 Drafts (Verified)

1. **`RFC 9298` — Proxying UDP in HTTP (`CONNECT-UDP`)**: Uses HTTP Extended CONNECT over HTTP/3 + **QUIC DATAGRAM frames (`RFC 9221`)** to tunnel unreliable UDP payloads without TCP-style head-of-line blocking ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/)).
   - _MTU Rule (Section 6.1)_: Because QUIC DATAGRAM frames cannot be fragmented, if a target UDP packet exceeds the outer QUIC Path MTU, the proxy **SHOULD NOT** fall back to reliable DATAGRAM capsules (which would break end-to-end unreliability and DPLPMTUD); it **SHOULD** drop the packet and send **ICMP Packet Too Big**.
   - _ECN Rule (Section 6.2)_: Because there is no inner IP header, a UDP proxy **MUST** ignore ECN bits from the target and set `Not-ECT` on outbound target packets.
2. **`RFC 9484` — Proxying IP in HTTP (`CONNECT-IP`)**: Extends MASQUE to full Layer-3 IP tunneling over mandatory TLS/QUIC encryption, using HTTP **Capsules** for dynamic IP address assignment and bidirectional route advertisement (enabling VPN concentrators and site-to-site routing over standard HTTPS/443, with optional IP-prefix / `ipproto` scoping) ([RFC 9484](https://www.rfc-editor.org/info/rfc9484/)).
3. **`draft-ietf-masque-quic-proxy-09` (July 2026, expires Jan 7, 2027)**: Authored by Tommy Pauly (Apple), allows a MASQUE proxy to reuse UDP 4-tuples across multiple proxied QUIC connections and adds a **QUIC short-header forwarding mode** that transforms and forwards inner QUIC packets without full re-encapsulation and double encryption ([draft-ietf-masque-quic-proxy-09](https://datatracker.ietf.org/doc/html/draft-ietf-masque-quic-proxy-09)).

### MASQUE vs. Iroh 1.0 Relays (Verified)

- **Iroh 1.0** (June 2026; `0.35x` public relay support ends **December 31, 2026**; [Iroh 1.0 Blog](https://www.iroh.computer/blog/v1), [Branch8 APAC Guide](https://branch8.com/posts/iroh-1-0-distributed-systems-protocol-apac-infrastructure)): Devices dial **32-byte Ed25519 public keys** instead of IPs, hole-punching directly over QUIC (n0 reports ~95% of connection data transfers directly peer-to-peer) and falling back to stateless HTTPS/443 relays when corporate firewalls block UDP.

| Dimension                        | HTTP/3 MASQUE (`RFC 9298` / `9484`)                                                    | Iroh 1.0 Relays                                                         |
| -------------------------------- | -------------------------------------------------------------------------------------- | ----------------------------------------------------------------------- |
| **Addressing Model**             | DNS hostname / IP:port (`CONNECT-UDP`) or IP prefixes (`CONNECT-IP`)                   | **32-byte cryptographic Node ID** (public key)                          |
| **Direct Hole-Punching**         | Not built-in (proxy stays in-path unless paired with ICE/STUN)                         | First-class automatic hole-punching (~95% direct traffic, vendor claim) |
| **Firewall / DPI Blending**      | Standard HTTP/3 on port 443 (indistinguishable from web HTTPS; two-hop privacy)        | Fallback over HTTPS/443 when UDP is blocked (loses direct latency win)  |
| **Double-Encryption Cost**       | Eliminated for QUIC via `draft-ietf-masque-quic-proxy-09` short-header mode            | Inner QUIC always E2E encrypted; relay forwards opaque framed packets   |
| **Enterprise / Browser Support** | Native in Safari/iCloud Private Relay, Chrome/Firefox proxy stacks, Cloudflare/Zscaler | Rust-first (`iroh` crate); limited browser support                      |

## Design Trade-Offs & Failure Modes

- **Failure Modes to Watch**:
  1. _UDP-Blocked Corporate Firewalls_: Both MASQUE-over-HTTP/3 and direct Iroh QUIC depend on UDP/443. When enterprise firewalls block UDP outright, MASQUE falls back to HTTP/2 Extended CONNECT (reintroducing TCP-over-TCP head-of-line blocking via DATAGRAM capsules), while Iroh falls back to TCP/HTTPS relays.
  2. _MTU Clamping & Blackholes_: Nested QUIC-in-QUIC (without `quic-proxy-09` forwarding) reduces inner effective MTU by ~40–80 bytes; misconfigured proxies that swallow ICMP Packet Too Big cause silent stalls on large frames.
  3. _Egress Proxy Abuse_: Exposing an unauthenticated or overly broad `CONNECT-UDP`/`CONNECT-IP` endpoint turns a relay into an open SSRF/amplification vector — strict authentication, target allowlists, and `Proxy-Status` error hygiene are mandatory ([MASQUE Security Hardening](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)).

## Cross-Platform / Wasm / Android & Relevance to `developing-today/code`

- **Fleet & Homelab Edge**: Use **Iroh 1.0** (with self-hosted stateless relays) when peers dial each other by cryptographic identity and want direct P2P hole-punching (`id` sync, Subduction, `iroh-blobs`). Use **MASQUE (`RFC 9298`/`9484`)** when tunneling generic IP/UDP or client-to-origin traffic through standard HTTP/3 infrastructure (e.g., Cloudflare WARP/Gateway or privacy-preserving two-hop relays) where browsers or OS VPN stacks must speak standards-track HTTPS/443.
- **Urgent Operational Date**: Note that n0's public relay support for **`iroh 0.35x` ends December 31, 2026** — any `developing-today/code` component still pinned to `0.35` must complete migration to **`iroh 1.0`** immediately.

## Primary Citations

1. [RFC 9298: Proxying UDP in HTTP (IETF)](https://www.rfc-editor.org/info/rfc9298/) — Extended CONNECT, QUIC DATAGRAM framing, Section 6.1 MTU/ICMP rules, Section 6.2 ECN rules.
2. [RFC 9484: Proxying IP in HTTP (IETF)](https://www.rfc-editor.org/info/rfc9484/) — `CONNECT-IP`, mandatory TLS/QUIC, capsule address/route assignment, scope limits.
3. [draft-ietf-masque-quic-proxy-09 (IETF, July 6, 2026)](https://datatracker.ietf.org/doc/html/draft-ietf-masque-quic-proxy-09) — UDP 4-tuple reuse and QUIC short-header forwarding mode.
4. [MASQUE: The Proxying Protocol Behind Modern Relay Privacy (June 26, 2026)](https://havenmessenger.com/blog/posts/masque-proxying-explained/) — Architectural synthesis of `RFC 9298`, `RFC 9484`, and `RFC 9221`.
5. [Iroh 1.0 — Dial Keys, not IPs (June 15, 2026)](https://www.iroh.computer/blog/v1) — Semver wire/API stability, ~95% direct transfer, Dec 31, 2026 `0.35x` relay sunset.
6. [Iroh 1.0 APAC Build Guide (Branch8, Nov 11, 2026)](https://branch8.com/posts/iroh-1-0-distributed-systems-protocol-apac-infrastructure) — Self-hosted stateless relays, firewall fallback, observability and key-management trade-offs.
