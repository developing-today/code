# HTTP/3 Datagrams (RFC 9297), Capsules & MASQUE `CONNECT-UDP` (RFC 9298) Relays

- **Slug**: `rfc9297-rfc9298-http3-datagrams-masque-connect-udp`
- **Category**: `protocols-standards`
- **Lane**: `lane-2` (`decentralization-and-protocols`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-03-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [MASQUE `CONNECT-IP` (RFC 9484) Mesh Tunneling](./masque-connect-ip-rfc9484-mesh-tunneling.md)
  - [WebTransport & WebRTC Data Channels](./webtransport-webrtc.md)
  - [Multi-Transport Carriers & Asymmetric Routing](../topics-concepts/multi-transport-carriers.md)
  - [Iroh P2P Networking Stack](../software-tools/iroh.md)

## 1. Executive Summary

Corporate firewalls, captive portals, and strict carrier-grade NATs routinely block arbitrary UDP ports (such as WireGuard's UDP 2408 or direct P2P QUIC ports) while permitting HTTPS on port 443. The IETF **MASQUE** (_Multiplexed Application Substrate over QUIC Encryption_) working group standardized three composable HTTP extensions—**RFC 9297** (HTTP Datagrams & Capsule Protocol), **RFC 9298** (`CONNECT-UDP`), and **RFC 9484** (`CONNECT-IP`)—that turn standard HTTP/3 servers on UDP 443 into multiplexed UDP and IP relays indistinguishable on the wire from ordinary HTTPS traffic ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/), [MASQUE Protocol Overview](https://velivpn.com/protocols/masque/)).

Production deployments at massive scale—**Apple iCloud Private Relay** (with `NERelayManager` custom relays since iOS 17) and **Cloudflare 1.1.1.1 / Zero Trust WARP** (defaulting to MASQUE on port 443 across desktop and mobile since December 2024)—prove MASQUE's viability as a universal P2P/mesh fallback carrier ([MASQUE Protocol Overview](https://velivpn.com/protocols/masque/)).

## 2. Protocol Mechanics (RFC 9297 + RFC 9298)

### Opening a `CONNECT-UDP` Tunnel

1. **HTTP/3 & HTTP/2 Extended CONNECT**: The client sends an Extended `CONNECT` request with `:protocol = connect-udp` and a path built from a URI template (default: `/.well-known/masque/udp/{target_host}/{target_port}/`). HTTP/1.1 uses `Upgrade: connect-udp` ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/)).
2. **2xx Response & Capsule Protocol**: A `2xx` response starts the **Capsule Protocol** (RFC 9297) on the request stream, with zero traditional HTTP message content.
3. **Unreliable Datagram Framing**: Over HTTP/3, UDP payloads are carried in **QUIC `DATAGRAM` frames** with **Context ID = 0**, preserving end-to-end unreliability and avoiding TCP-over-TCP head-of-line blocking. Over HTTP/2 or HTTP/1.1 (when UDP 443 itself is blocked), datagrams fall back to `DATAGRAM` capsules serialized inside the reliable TCP stream ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/)).

## 3. MASQUE (`CONNECT-UDP`) vs. Tailscale DERP vs. Iroh Relays

| Dimension                 | MASQUE `CONNECT-UDP` (RFC 9298)                                                    | Tailscale DERP                          | Iroh Relay                        |
| ------------------------- | ---------------------------------------------------------------------------------- | --------------------------------------- | --------------------------------- |
| **Wire Transport**        | HTTP/3 QUIC `DATAGRAM` (UDP 443) + H2/H1 TCP fallback                              | HTTPS WebSocket/HTTP Upgrade (TCP 443)  | HTTPS/WebSocket relay (TCP 443)   |
| **Multiplexing with Web** | Native (shares HTTP/3 origin on port 443)                                          | Dedicated relay upgrade path            | Dedicated relay server            |
| **Head-of-Line Blocking** | None over HTTP/3 QUIC `DATAGRAM`; present on H2 fallback                           | Present (TCP stream)                    | Present (TCP stream)              |
| **Target Addressing**     | Arbitrary `target_host:target_port` (proxy)                                        | Node public key (addressed by identity) | NodeId public key                 |
| **Self-Hosting Tooling**  | Still maturing across HTTP stacks (e.g., Netty tracking RFC 9297/9298 in Dec 2026) | Mature Go binary (`derper`)             | Mature Rust binary (`iroh-relay`) |

_Verified facts_: RFC 9297/9298 mechanics, Context ID 0, MTU/ECN rules, Cloudflare WARP's December 2024 switch to MASQUE default, and Netty's December 2026 open tracking issue ([netty#18605](https://github.com/netty/netty/issues/18605)) are directly grounded in primary docs.

## 4. Failure Modes & RFC Normative Pitfalls

1. **MTU Overshoot & Capsule Downgrade Anti-Pattern**: QUIC `DATAGRAM` frames cannot be fragmented. Per **RFC 9298 Section 6.1**, if a UDP proxy receives a UDP payload from the target that exceeds the QUIC `DATAGRAM` PMTU, it **SHOULD NOT** fall back to sending it inside a reliable `DATAGRAM` capsule (which breaks DPLPMTUD and injects head-of-line blocking); instead it **SHOULD drop the packet and emit an ICMP Packet Too Big** ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/)).
2. **ECN Marking Leakage**: Per **RFC 9298 Section 6.2**, because `CONNECT-UDP` has no inner IP header, proxies **MUST ignore ECN bits** on incoming target packets and **MUST set Not-ECT** on outgoing packets toward the target.
3. **HTTP/2 TCP Fallback Meltdown**: When UDP 443 is blocked and a client falls back to HTTP/2 `DATAGRAM` capsules, running QUIC-inside-TCP reintroduces nested retransmission collapse unless inner congestion control or relay pacing is carefully tuned.
4. **Open-Proxy Abuse Risk**: Unlike identity-addressed Iroh/DERP relays, a raw `CONNECT-UDP` proxy can relay packets to arbitrary IP:port destinations; self-hosted MASQUE relays **must** authenticate clients (mTLS / JWT / signed tokens) and allowlist destination CIDRs/ports.

## 5. Cross-Platform, Wasm & Android Implications

- **Browser Limitation**: Browser JavaScript/Wasm apps cannot open raw `CONNECT-UDP` sockets directly (browsers expose `WebTransport` over HTTP/3 datagrams instead; see [WebTransport & WebRTC](./webtransport-webrtc.md)). MASQUE is primarily a **native/mobile/OS-level** relay protocol (e.g., iOS `NERelayManager`, Android VPN/QUIC clients, Rust `quiche`/`h3` binaries).
- **Cloudflare Edge Synergy**: Because Cloudflare already operates global MASQUE infrastructure for WARP and supports HTTP/3 + WebTransport at the edge, Fleet services can use standard port 443 HTTP/3 relays without opening exotic firewall ports.

## 6. Concrete Relevance to `developing-today/code`

- **Multi-Transport Carrier Ladder**: In `developing-today/code`'s carrier fallback hierarchy (see [Multi-Transport Carriers](../topics-concepts/multi-transport-carriers.md)), treat **direct QUIC** as Tier 1, **MASQUE `CONNECT-UDP` over HTTP/3** (for native/mobile nodes) or **WebTransport** (for browsers) as Tier 2, and **TCP 443 HTTP/2 / WebSocket relays (`iroh-relay`)** as Tier 3 when UDP 443 is blocked.
- **No Unauthenticated `CONNECT-UDP` on Fleet**: If deploying a MASQUE relay on Fleet, gate `/.well-known/masque/udp/...` behind mTLS or NATS/JWT credentials and restrict destination ports to known peer/relay ranges.

## 7. Primary Citations

- IETF RFC Editor, [RFC 9298: Proxying UDP in HTTP (`CONNECT-UDP`, MTU & ECN Rules)](https://www.rfc-editor.org/info/rfc9298/)
- Veli Protocol Reference (Dec 2, 2026), [MASQUE Protocol Explained: RFC 9297, RFC 9298, RFC 9484, iCloud Private Relay & Cloudflare WARP](https://velivpn.com/protocols/masque/)
- GitHub (`netty/netty`, Dec 1, 2026), [Issue #18605 — HTTP/3 Support for HTTP Datagrams (RFC 9297) and Extended CONNECT (`CONNECT-UDP`, RFC 9298)](https://github.com/netty/netty/issues/18605)
