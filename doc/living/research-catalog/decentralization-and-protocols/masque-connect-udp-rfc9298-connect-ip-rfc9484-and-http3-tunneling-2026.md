# MASQUE (`CONNECT-UDP` RFC 9298, `CONNECT-IP` RFC 9484) & HTTP/3 Tunneling (2026)

- **Slug**: `masque-connect-udp-rfc9298-connect-ip-rfc9484-and-http3-tunneling-2026`
- **Category**: HTTP/3 Proxying, QUIC Datagrams & Relay/VPN Transports
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [MASQUE CONNECT-UDP & Envoy Hardening for Fleet and id Starter](./masque-connect-udp-and-envoy-hardening-for-fleet-and-id-starter.md)
  - [Quinn (`quinn-rs`) QUIC Protocol Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
  - [wtransport 0.6–0.7.2 Rust WebTransport over HTTP/3](./wtransport-06-to-072-2025-2026-rust-webtransport-over-http3-quinn-accept-with-headers-and-browser-to-rust-streams-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By **late 2026**, the **IETF MASQUE** (Multiplexed Application Substrate over QUIC Encryption) standards family has moved from niche privacy relays into mainstream SASE, VPN, and NAT-traversal infrastructure ([Beyond Traditional VPNs: MASQUE — June 2026](https://instatunnel.my/blog/masque-the-http3-tunneling-protocol-redefining-network-proxying), [IETF MASQUE Charter](https://datatracker.ietf.org/wg/masque/about/)). Anchored by **RFC 9298** (`CONNECT-UDP`, Aug 2022) and **RFC 9484** (`CONNECT-IP`, Oct 2023) atop **RFC 9000** (QUIC), **RFC 9221** (QUIC DATAGRAM), **RFC 9114** (HTTP/3), and **RFC 9297** (HTTP Datagrams & Capsule Protocol), MASQUE tunnels arbitrary UDP or IP payloads over standard port `UDP/443` ALPN `h3` connections—with mandatory HTTP/2 Capsule fallback when UDP is blocked. Production deployments include **Apple iCloud Private Relay** and **Cloudflare WARP / Zero Trust**, where Cloudflare reports **78%** of CDN-served traffic already uses HTTP/3, allowing MASQUE tunnels to blend into ordinary web traffic rather than presenting an exotic VPN fingerprint ([InstaTunnel — June 2026](https://instatunnel.my/blog/masque-the-http3-tunneling-protocol-redefining-network-proxying)).

## 2. Protocol Stack & 2025–2026 Extension Drafts

| Specification                                                          | Role                                                                                                                                          | Status / Relevance                                                                                                                                                     |
| ---------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **RFC 9297** (HTTP Datagrams & Capsules)                               | Maps unreliable QUIC datagrams (`RFC 9221`) and reliable HTTP/2 or HTTP/3 Capsule streams onto an HTTP request stream                         | Transport foundation for both `CONNECT-UDP` and `CONNECT-IP`                                                                                                           |
| **RFC 9298** (`CONNECT-UDP`)                                           | Extended `CONNECT` (`:protocol = connect-udp`, `:path = /.well-known/masque/udp/<host>/<port>/`) for L4 UDP proxying without TUN/TAP plumbing | Enables proxying QUIC, WireGuard, WebRTC, or P2P UDP flows over standard HTTP/3 proxies                                                                                |
| **RFC 9484** (`CONNECT-IP`)                                            | Proxies Layer 3 IP packets over HTTP/3 datagrams or HTTP/2 capsules                                                                           | Full VPN replacement (used by Cloudflare WARP MASQUE mode)                                                                                                             |
| **`draft-ietf-masque-connect-ethernet`**                               | Layer 2 Ethernet frame tunneling over HTTP                                                                                                    | Site-to-site L2 overlays evaluated in ANRW '26 ([Holzinger et al. — July 2026](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/holzinger-anrw2026.pdf)) |
| **`CONNECT-UDP-Listen` & `draft-rosomakho-masque-reverse-connect-00`** | Server-initiated inbound UDP (STUN/TURN replacement) and Reverse HTTP CONNECT (Apr 2025)                                                      | Lets NAT-bound agents accept inbound sessions through an HTTP/3 edge proxy without bespoke relay protocols                                                             |

## 3. Benchmarks & Academic Evaluation (ANRW '26)

In **July 2026** at **ACM/IRTF ANRW '26** (Vienna), Holzinger et al. evaluated a MASQUE VPN prototype built on a multipath fork of **Cloudflare `quiche`** supporting UDP, IP, and Ethernet proxying, nested multi-hop MASQUE overlays, and experimental **Tetrys convolutional FEC** over QUIC streams/Capsules ([Reliable Virtual Private Networks with MASQUE — ANRW '26](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/holzinger-anrw2026.pdf)):

- **Baseline Throughput & Bottleneck**: Unimpaired forwarding reached **~500 Mbit/s**, bottlenecked by the kernel `tun` device rather than `quiche` itself (and noting Cloudflare shipped major upstream `quiche` congestion-control improvements after early 2025).
- **Congestion Control Under Bottleneck Impairment**: Without outer congestion control, **WireGuard** suffered **42.34%** end-to-end packet loss and **OpenVPN** suffered **40.53%** E2E loss by overflowing bottleneck queues. MASQUE's outer QUIC congestion control throttled the sending rate, yielding substantially lower E2E and inner-link loss.
- **Loss-Induced Tail Delay**: Under random and burst loss, MASQUE and OpenVPN both exhibited **~100 ms** long-tail delay; properly tuned **Tetrys FEC** over Capsules reduced loss-induced delay spikes.

## 4. Production Proxy Security Hardening (2026)

Operating a `CONNECT-UDP` proxy exposes an HTTP/3 edge to SSRF, UDP amplification/reflection, and covert-channel risks ([MASQUE and CONNECT-UDP Proxy Security Hardening — May 2026](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)):

1. **Mandatory HTTP/3 Auth**: Enforce `Authorization` (Bearer JWT/tenant token) or mTLS before accepting `:method=CONNECT :protocol=connect-udp`, propagating `x-tenant` for downstream telemetry.
2. **Proxy-Side DNS Resolution & Egress Denylist**: Never trust client-resolved IPs. Resolve `<host>` at the proxy and reject cloud metadata IPs (`169.254.169.254`, `fd00:ec2::254`), RFC1918, and link-local ranges _after_ resolution to defeat DNS-rebinding SSRF.
3. **Dual-Layer Rate Limits**: Cap both capsule/datagram rates and concurrent tunnels per tenant (recommended baseline: **50 concurrent tunnels**, **50k datagrams/sec**, **100 Mbit/s** sustained).
4. **Idle-Tunnel & Max-Duration Reapers**: Because UDP tunnels do not self-close, enforce `idle_timeout: 30s` and `max_stream_duration: 3600s` to force periodic re-authentication.
5. **Wire-Level Shape Telemetry**: Alert on tenants exceeding **10×** their 30-day p95 datagram rate, downstream:upstream byte ratios **> 100** (reflection indicator), or > 100/min unauthenticated `CONNECT-UDP` attempts per IP.

## 5. Failure Modes, Cross-Platform & Wasm Implications

- **Double Congestion Control & MTU Overhead**: Tunneling QUIC-inside-QUIC (e.g., Iroh over MASQUE) risks nested loss-recovery oscillation unless unreliable HTTP/3 Datagrams (`RFC 9297`) are used without reliable Capsule fallback; HTTP/2 TCP fallback introduces TCP-over-TCP meltdown under loss.
- **Browser / Wasm Gap**: Standard browsers do not expose raw `CONNECT-UDP` sockets to JavaScript/Wasm (they expose **WebTransport** instead), so MASQUE applies to native Rust/Android/desktop clients (`quiche`, `quinn`, `tokio-quiche`) and edge gateways, while browsers remain on WebTransport/HTTP/3.

## 6. Concrete Relevance to `developing-today/code`

- **`fleet` & `super` Edge Traversal**: Replacing bespoke UDP relay protocols with standard `RFC 9298` `CONNECT-UDP` (and tracking `Reverse-CONNECT` for inbound edge agents) lets homelab and `fleet` nodes traverse strict corporate/carrier firewalls through standard Envoy or Cloudflare HTTP/3 edges with unified auth and telemetry.
- **`id` P2P Relay Fallback**: `id` native clients on restrictive networks can tunnel QUIC/Iroh UDP traffic over `CONNECT-UDP` when direct hole-punching fails, avoiding kernel `TUN` privileges on unrooted Android and desktop hosts.
- **Verification Status**: RFC numbers, ANRW '26 metrics (500 Mbit/s TUN cap, 42.34%/40.53% loss), and Envoy hardening parameters are primary-source verified; Cloudflare's 78% HTTP/3 figure is attributed to Cloudflare Radar 2025 via InstaTunnel.

## 7. Primary Citations

- [Reliable Virtual Private Networks with MASQUE — Holzinger et al., ACM/IRTF ANRW '26 (July 20, 2026)](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/holzinger-anrw2026.pdf)
- [MASQUE and CONNECT-UDP Proxy Security Hardening — Systems Hardening (May 8, 2026)](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)
- [Beyond Traditional VPNs: MASQUE HTTP/3 Tunneling — InstaTunnel (June 7, 2026)](https://instatunnel.my/blog/masque-the-http3-tunneling-protocol-redefining-network-proxying)
- [IETF MASQUE Working Group Charter](https://datatracker.ietf.org/wg/masque/about/)
