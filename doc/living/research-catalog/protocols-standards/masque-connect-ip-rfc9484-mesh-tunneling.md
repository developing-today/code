# MASQUE `CONNECT-IP` (RFC 9484) — Proxying IP Packets Over HTTP/3

- **Slug**: `masque-connect-ip-rfc9484-mesh-tunneling`
- **Category**: `protocols-standards`
- **Lane**: `lane-2` (`decentralization-and-protocols`)
- **Status**: `r2` (Deep Research Article)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-02-27`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [HTTP/3 Datagrams (RFC 9297) & MASQUE `CONNECT-UDP` (RFC 9298)](./rfc9297-rfc9298-http3-datagrams-masque-connect-udp.md)
  - [Multi-Transport Carriers & Asymmetric Routing](../topics-concepts/multi-transport-carriers.md)
  - [MASQUE `CONNECT-UDP` (RFC 9298), `CONNECT-IP` (RFC 9484) & HTTP/3 Tunneling (2026)](../decentralization-and-protocols/masque-connect-udp-rfc9298-connect-ip-rfc9484-and-http3-tunneling-2026.md)
  - [tokio-quiche 0.23, h3i Qlog Replay & ANRW'26 Multipath MASQUE Scheduling](../decentralization-and-protocols/tokio-quiche-023-h3i-qlog-replay-quiche-h3-bridge-and-anrw26-cooperative-multipath-masque-scheduling-2026.md)
  - [Mullvad GotaTun & Rosenpass Rust Userspace WireGuard Hardening](../decentralization-and-protocols/mullvad-gotatun-01-to-0103-and-rosenpass-023-2025-2026-rust-userspace-wireguard-daita-aws-lc-rs-security-hardening-and-pq-psk-rotation-for-fleet-and-homelab-2026.md)

## Overview & Protocol Evolution

**RFC 9484 (*Proxying IP in HTTP*)** was published as an IETF Proposed Standard on October 19, 2023 (updating RFC 9298, with verified errata synced through June 2025 and RFC Editor metadata updated May 2026) ([IETF Datatracker RFC 9484 History](https://datatracker.ietf.org/doc/rfc9484/history/)). While standard HTTP `CONNECT` proxies TCP streams and RFC 9298 (`CONNECT-UDP`) proxies single-target UDP flows, neither can carry arbitrary IP protocols (ICMP, ESP, GRE, SCTP) or preserve IP header fields across a routed Layer-3 boundary. RFC 9484 closes that gap by defining an HTTP-negotiated IP tunnel over HTTP/3 (preferred, via QUIC unreliable `DATAGRAM` frames), HTTP/2, or HTTP/1.1 ([IETF draft-ietf-masque-connect-ip](https://datatracker.ietf.org/doc/html/draft-ietf-masque-connect-ip-08)).

Because `CONNECT-IP` runs inside standard TLS 1.3 and HTTP/3 on UDP port 443—with seamless fallback to HTTP/2 over TCP port 443 when UDP is blocked—it has rapidly become the default firewall-traversal VPN carrier for major commercial and enterprise platforms, including Cloudflare WARP (which transitioned its default client protocol from WireGuard to MASQUE) and Apple Network Relay MDM deployments ([MASQUE vs WireGuard 2026](https://www.vpnsmith.com/en/blog/cloudflare-warp-vs-wireguard-self-host-2026); [Beneath the MASQUE — Apple Network Relay](https://jedda.me/beneath-the-masque-network-relay-on-apple-platforms/)).

## Wire Architecture, Capsules & State Model

### Session Negotiation & URI Templates

A client discovers its IP proxy via an RFC 6570 Level 3 (or lower) URI Template (e.g., `https://proxy.example.org/.well-known/masque/ip/{target}/{ipproto}/`) and opens a tunnel stream using the `connect-ip` upgrade token:

- **HTTP/2 & HTTP/3**: Uses Extended `CONNECT` with `:method = CONNECT`, `:protocol = connect-ip`, `:authority`, `:scheme`, and expanded `:path` pseudo-headers. Neither the request nor a successful `2xx` response carries HTTP message content; the stream immediately transitions to the RFC 9297 Capsule Protocol ([IETF draft-ietf-masque-connect-ip](https://datatracker.ietf.org/doc/html/draft-ietf-masque-connect-ip-08)).
- **HTTP/1.1**: Uses `Upgrade: connect-ip` for environments that cannot terminate HTTP/2 or HTTP/3.
- **Request Scoping**: Unlike `CONNECT-UDP`, which binds to one host/port, a `CONNECT-IP` request can tunnel arbitrary destinations (remote-access VPN or site-to-site routing) or restrict scope via URI template variables to a specific IP prefix or IP protocol number.

### Control-Plane Capsules vs. Data-Plane Datagrams

RFC 9484 separates Layer-3 control signaling (reliable HTTP stream via Capsules) from IP packet forwarding (unreliable HTTP/3 Datagrams or stream-encapsulated `DATAGRAM` capsules on HTTP/2):

| Mechanism | Transport Plane | Role in RFC 9484 | Key Operational Detail |
| :--- | :--- | :--- | :--- |
| `ADDRESS_ASSIGN` | Capsule (reliable stream) | Assigns one or more IPv4/IPv6 prefixes to peer | Bidirectional; supports both remote-access and site-to-site |
| `ADDRESS_REQUEST` | Capsule (reliable stream) | Requests specific IP prefixes (or any prefix) | Allows persistent client addressing across reconnects |
| `ROUTE_ADVERTISEMENT` | Capsule (reliable stream) | Advertises routable IP ranges & allowed IP protocols | Ranges must be strictly sorted by IP version, protocol, and start IP |
| HTTP Datagram (`Context ID = 0`) | QUIC `DATAGRAM` (HTTP/3) or `DATAGRAM` Capsule (HTTP/2) | Carries raw IPv4/IPv6 packets | Avoids TCP-over-TCP head-of-line blocking when over HTTP/3 |

Strict canonical ordering of `ROUTE_ADVERTISEMENT` ranges (sorted by IP version, IP protocol, then non-overlapping start/end addresses) enables deterministic proxy validation and prevents ambiguous routing table injection ([IETF draft-ietf-masque-connect-ip](https://datatracker.ietf.org/doc/html/draft-ietf-masque-connect-ip-08)).

## `CONNECT-IP` vs. Kernel WireGuard: Performance, Overhead & Trade-Offs

| Dimension | MASQUE `CONNECT-IP` (RFC 9484 over HTTP/3) | Kernel WireGuard (Linux / macOS / Android) |
| :--- | :--- | :--- |
| **Outer Transport & Port** | TLS 1.3 + QUIC/HTTP/3 on UDP 443; HTTP/2 TCP 443 fallback | Custom Noise_IKpsk2 over UDP (default 51820) |
| **Per-Packet Header Overhead** | Variable QUIC short header + HTTP/3 Quarter Stream ID + Context ID (~30–45+ bytes before outer UDP/IP) | Fixed 32-byte WireGuard data header + outer UDP/IP |
| **Execution Context** | Userspace QUIC stack + TUN/Wintun device copies | In-kernel crypto & routing on Linux; userspace `wireguard-go`/`GotaTun` on mobile/macOS |
| **Firewall & NAT Traversal** | High: looks like standard HTTPS/HTTP/3 traffic on port 443; supports TCP 443 fallback | Moderate: UDP-only; easily blocked or rate-limited by corporate/hotel firewalls |
| **Roaming & Mobility** | Native QUIC Connection Migration across Wi-Fi/cellular | Fast implicit roaming via authenticated source IP updates; needs ~25s keepalive behind NAT |
| **Cryptography & PQ** | Standard TLS 1.3 cipher suites; post-quantum ML-KEM key agreement available in modern BoringSSL/WARP clients | Fixed Curve25519 + ChaCha20-Poly1305; PQ requires external PSK rotation (e.g., Rosenpass) |

### Failure Modes & Operational Pitfalls

1. **TCP-over-TCP Meltdown on HTTP/2 Fallback**: When UDP 443 is blocked and a `CONNECT-IP` client falls back to HTTP/2 over TCP (`DATAGRAM` capsules on a single TCP stream, as in `usque --http2`), inner TCP congestion control collides with outer TCP retransmissions under packet loss, causing severe tail-latency spikes.
2. **MTU & Fragmentation Cliffs**: Stacking outer IP + UDP + QUIC + HTTP/3 Datagram framing + inner IP reduces effective inner MTU (typically ~1280 bytes safe floor for IPv6 compliance). Missing Path MTU Discovery (`DPLPMTUD`) causes silent blackholing of large inner packets.
3. **Userspace TUN Copy Bottleneck**: On Linux gateways, moving packets between a `TUN` interface and a userspace QUIC stack incurs syscall and context-switch overhead compared to kernel WireGuard unless mitigated with UDP GSO/GRO batching (`quinn-udp`, `tokio-quiche`) and zero-copy buffer pools.
4. **Censorship Fingerprinting**: While MASQUE bypasses naïve port blocks, sophisticated state firewalls (e.g., Great Firewall deployments reported by operators) can still block QUIC/HTTP/3 endpoints by SNI or IP range ([MASQUE vs WireGuard 2026](https://www.vpnsmith.com/en/blog/cloudflare-warp-vs-wireguard-self-host-2026)).

## Open-Source `CONNECT-IP` Ecosystem Survey (Self-Hosted `Fleet` Gateways)

- **`quic-go/connect-ip-go`** (Go, MIT): Official companion to `quic-go` and `masque-go`, providing both RFC 9484 client and server primitives on top of `quic-go`'s HTTP/3 and RFC 9297 Datagram implementation ([The quic-go Protocol Suite](https://quic-go.net/docs/); [quic-go GitHub](https://github.com/quic-go/quic-go)). Best turnkey starting point for prototyping a self-hosted `Fleet` `CONNECT-IP` gateway.
- **`usque` / `FireMasterK/usque-rs`** (Go/Rust ecosystem): Open-source reimplementation of Cloudflare WARP's MASQUE `CONNECT-IP` client supporting Linux/macOS/Windows (`wintun.dll`)/Android `arm64`, exposing native TUN, SOCKS5, HTTP proxy, port-forwarding, and `--http2` TCP fallback modes ([FireMasterK/usque-rs](https://github.com/FireMasterK/usque-rs)).
- **Cloudflare `quiche` + `tokio-quiche`** (Rust, BSD-2-Clause): Provides production-hardened HTTP/3, RFC 9297 Datagrams, and BoringSSL PQ TLS; requires building the RFC 9484 Capsule state machine and TUN bridge above `quiche::h3`, but yields Cloudflare-edge parity and zero-copy `BufFactory` datagram handling.
- **Cross-Platform / Wasm / Android Implications**: On Android, `VpnService` already routes packets through a userspace TUN file descriptor, neutralizing Linux kernel WireGuard's in-kernel advantage and making userspace `CONNECT-IP` (via Rust FFI or Go `gomobile`) competitive in battery and throughput while surviving restrictive cellular/enterprise networks. Browser Wasm cannot open raw TUN interfaces or arbitrary UDP sockets directly, so Wasm clients remain limited to WebTransport/HTTP/3 streams rather than host-level `CONNECT-IP` tunnels.

## Evidence Boundaries: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - RFC 9484 was published October 19, 2023 as an IETF Proposed Standard updating RFC 9298, defining the `connect-ip` upgrade token, `ADDRESS_ASSIGN`/`ADDRESS_REQUEST`/`ROUTE_ADVERTISEMENT` capsules, and Context ID 0 HTTP Datagram payload framing ([IETF Datatracker RFC 9484 History](https://datatracker.ietf.org/doc/rfc9484/history/); [IETF draft-ietf-masque-connect-ip](https://datatracker.ietf.org/doc/html/draft-ietf-masque-connect-ip-08)).
  - `quic-go` maintains a dedicated `connect-ip-go` implementation for RFC 9484 alongside `masque-go` for RFC 9298 ([The quic-go Protocol Suite](https://quic-go.net/docs/)).
  - `usque` implements Cloudflare WARP's RFC 9484 MASQUE mode with native TUN, SOCKS5, HTTP proxy, and HTTP/2 TCP fallback modes ([FireMasterK/usque-rs](https://github.com/FireMasterK/usque-rs)).
- **Vendor / Operator Claims**:
  - Cloudflare documentation (cited October 2026) reports WARP defaults to MASQUE over UDP 443 with TLS 1.3 and post-quantum key agreement on Android 2.4.3+ and iOS 1.11.1+ ([MASQUE vs WireGuard 2026](https://www.vpnsmith.com/en/blog/cloudflare-warp-vs-wireguard-self-host-2026)).
  - Community operator reports indicate lower perceived latency on Cloudflare WARP's native MASQUE app than on unsupported WireGuard profiles, while self-hosted Linux kernel WireGuard typically achieves higher raw single-flow throughput on identical paths ([MASQUE vs WireGuard 2026](https://www.vpnsmith.com/en/blog/cloudflare-warp-vs-wireguard-self-host-2026)).
- **Speculation & Open Benchmarks**:
  - Exact CPU-per-Gbps delta between `connect-ip-go`, a `tokio-quiche` RFC 9484 daemon, and Linux kernel WireGuard on `Fleet` ARM64/x86_64 nodes remains unmeasured in-repo and requires controlled `iperf3` + `perf` benchmarking with GSO/GRO enabled.

## Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Fleet` (Mesh & Homelab Gateways)**: Use kernel WireGuard (or `GotaTun`) as the primary low-overhead inter-node fabric where UDP 51820 is open, and deploy a `connect-ip-go` (prototype) or Rust `quiche`/`quinn` RFC 9484 gateway on port 443 as the **multi-transport fallback carrier** for laptops, phones, and edge nodes trapped behind restrictive hotel/corporate firewalls.
- **`id` (Identity & Zero-Trust Access)**: Pair RFC 9484's HTTP Extended `CONNECT` handshake with `id` OIDC/mTLS bearer tokens or SPIFFE client certs to authenticate per-device Layer-3 tunnels without maintaining separate WireGuard static key registries.
- **`Super` & `Launchpad`**: Enable zero-config remote access to homelab/dev environments (`Super` control planes, `Launchpad` preview deployments) from restricted networks over standard HTTPS port 443, reusing existing TLS termination and observability pipelines.
- **`Roc`**: Indirect relevance—`Roc` multiplayer/arcade sessions benefit from `CONNECT-UDP` (RFC 9298) rather than full L3 `CONNECT-IP` when relaying game datagrams, avoiding double IP encapsulation overhead.

## Primary Citations

1. [IETF Datatracker — RFC 9484 History (*Proxying IP in HTTP*)](https://datatracker.ietf.org/doc/rfc9484/history/)
2. [IETF — `draft-ietf-masque-connect-ip-08` (Protocol & Capsule Specification)](https://datatracker.ietf.org/doc/html/draft-ietf-masque-connect-ip-08)
3. [The `quic-go` Protocol Suite (`connect-ip-go` & `masque-go`)](https://quic-go.net/docs/)
4. [`quic-go/quic-go` — GitHub Repository](https://github.com/quic-go/quic-go)
5. [`FireMasterK/usque-rs` — Open-Source MASQUE `CONNECT-IP` Client](https://github.com/FireMasterK/usque-rs)
6. [MASQUE vs WireGuard: Is Cloudflare WARP Faster? (2026)](https://www.vpnsmith.com/en/blog/cloudflare-warp-vs-wireguard-self-host-2026)
7. [Beneath the MASQUE — Network Relay Technology on Apple Platforms](https://jedda.me/beneath-the-masque-network-relay-on-apple-platforms/)
8. [MASQUE Protocol Overview (VeliVPN)](https://velivpn.com/protocols/masque/)
