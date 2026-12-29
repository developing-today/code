# MASQUE `CONNECT-UDP` & Envoy Hardening for `fleet` and `id`

- **Slug**: `masque-connect-udp-and-envoy-hardening-for-fleet-and-id-starter`
- **Category**: HTTP/3 Relay Architecture & Edge Security
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (promoted deep research; expanded from `r1` starter draft)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-03-25`
- **Tracking**: `Refs #20785`
- **Related Items**:
  - [MASQUE (`CONNECT-UDP` RFC 9298, `CONNECT-IP` RFC 9484) & HTTP/3 Tunneling (2026)](./masque-connect-udp-rfc9298-connect-ip-rfc9484-and-http3-tunneling-2026.md)
  - [HTTP/3 MASQUE, Cloudflare Privacy Proxy, Cloudflare Mesh & Envoy Hardening (Late 2026 Refresh)](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)
  - [Quinn (`quinn-rs`) QUIC Protocol Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
  - [Cloudflare `quiche` (`0.26`–`0.30.2`): Boring 5 PQ, Zero-Copy Datagrams & FFI Hardening](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)

## 1. Executive Summary

Deploying a hardened **Envoy HTTP/3 `CONNECT-UDP`** (RFC 9298) ingress in front of `fleet` / `super` clusters gives native Rust and unrooted Android `id` clients a standards-compliant `UDP/443` relay fallback **without** requiring root `TUN` interfaces or custom relay daemons ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/), [MASQUE & CONNECT-UDP Proxy Security Hardening](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)).

This promotion resolves the three open architecture questions from the starter draft:

1. **`quiche` vs. `quinn` Client Stack**: Keep `id` native/Android clients on pure-Rust **`quinn`** (`quinn-proto >= 0.11.19`) for zero C++ FFI portability, while noting that **RFC 9298 §6.1** forbids falling back to reliable HTTP/3 `DATAGRAM` capsules for oversized payloads (preventing TCP-style nested loss oscillation).
2. **Envoy DNS-Rebinding & SSRF Defense**: Codify the 5-control Envoy hardening profile plus a 4-case DNS-rebinding validation suite (`169.254.169.254`, `fd00:ec2::254`, RFC 1918, percent-encoded IPv6 literals).
3. **Inbound Reverse-Tunnel Standards (Late 2026)**: **`draft-ietf-masque-connect-udp-listen-16`** (`CONNECT-UDP Bind`) has achieved working interop (`go-quic` ↔ Google `QUICHE`) and is nearing final standardization, whereas **`draft-rosomakho-masque-reverse-connect-01`** (published Jun 21, 2026; expired Dec 23, 2026) remains an early individual work-in-progress draft ([draft-ietf-masque-connect-udp-listen-16](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/), [draft-rosomakho-masque-reverse-connect-01](https://datatracker.ietf.org/doc/html/draft-rosomakho-masque-reverse-connect)).

## 2. Client Transport Comparison: `quiche 0.30.2` vs. `quinn 0.11.12` for Nested Iroh QUIC

When carrying inner Iroh QUIC datagrams inside an outer HTTP/3 `CONNECT-UDP` tunnel, two protocol invariants dominate performance:

1. **No Reliable Capsule Fallback on MTU Exceedance (RFC 9298 §6.1)**: Outer QUIC `DATAGRAM` frames (RFC 9221) cannot be fragmented. If an inner Iroh QUIC packet exceeds the outer Path MTU, the proxy **SHOULD NOT** fall back to a reliable `DATAGRAM` capsule—it **SHOULD** drop the packet and signal ICMP Packet Too Big so inner DPLPMTUD shrinks the payload ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/)).
2. **Tunnel Reaper Cadence vs. Long-Lived Iroh Sessions**: Enforcing Envoy's recommended `idle_timeout: 30s` and `max_stream_duration: 3600s` requires the `id` client's `CONNECT-UDP` wrapper to maintain lightweight QUIC keepalives (or accept transparent reconnects after idle) and proactively establish a replacement `CONNECT-UDP` stream before the 3600-second forced re-auth cutoff ([MASQUE & CONNECT-UDP Proxy Security Hardening](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)).

| Dimension                      | `cloudflare/quiche 0.30.2`                                                                                                                                        | `quinn 0.11.12` / `quinn-proto >= 0.11.19`                                              |
| :----------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------- |
| **Datagram & Buffer Model**    | Sans-I/O with zero-copy `BufFactory` (`dgram_send_buf`/`dgram_recv_buf`) and RFC 9297 `h3::WireErrorCode::DatagramError`                                          | Tokio async + `quinn-udp` GSO/GRO/ECN batching; native Iroh transport foundation        |
| **TLS & Build Graph**          | `boring-rs 5.x` (PQ enabled by default; multi-packet `ClientHello` watchout; C++ runtime link for static C)                                                       | Pure Rust `rustls 0.23` (`aws-lc-rs` / `ring`); clean Nix/Android cross-compile         |
| **Empirical MASQUE Benchmark** | Evaluated in ANRW '26 (Holzinger et al.): ~500 Mbit/s TUN-bound baseline; outer QUIC CC cut E2E loss dramatically vs. WireGuard (`42.34%`) and OpenVPN (`40.53%`) | No comparable ANRW '26 MASQUE VPN benchmark published yet; requires local lab profiling |
| **Recommended Role**           | Server-side / edge C-FFI or custom `io_uring` gateways                                                                                                            | `id` native Rust & unrooted Android clients (zero root `TUN` needed)                    |

## 3. Envoy Hardening & DNS-Rebinding Validation Matrix

An Envoy `HttpConnectionManager` (`codec_type: HTTP3`, `upgrade_type: connect-udp`) serving `/.well-known/masque/udp/{host}/{port}/` must enforce all five May 2026 controls ([MASQUE & CONNECT-UDP Proxy Security Hardening](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)):

1. **HTTP/3-Layer Auth**: Require `Authorization: Bearer <tenant-token>` or client mTLS prior to tunnel accept; forward `x-tenant` for audit logs.
2. **Proxy-Side DNS + Post-Resolution Denylist**: Resolve `<host>` _only_ at the proxy and check the resolved IP against a denylist (`169.254.169.254`, `fd00:ec2::254`, RFC 1918, link-local) plus a positive tenant FQDN allowlist.
3. **Two-Tier Rate Limits**: `envoy.filters.http.local_ratelimit` on capsules + `envoy.filters.http.admission_control` on concurrent tunnels (`50` concurrent tunnels/tenant, `50k` datagrams/sec, `100 Mbit/s` sustained).
4. **Idle & Max-Duration Reapers**: `idle_timeout: 30s`, `max_stream_duration: 3600s`.
5. **SIEM Wire-Shape Alerts**: `>10x` 30-day p95 datagram rate, `downstream:upstream` byte ratio `>100` (reflection), target resolving to private IP, or `>100/min` unauthenticated `CONNECT-UDP` requests from one IP.

### Mandatory DNS-Rebinding & SSRF Test Cases

| Test Case                       | Attack Vector                                                                                                          | Expected Hardened Envoy Outcome                                                                                                               |
| :------------------------------ | :--------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------- |
| **Dual-A Record Bypass**        | Allowlisted FQDN returns both a public IP and `169.254.169.254`                                                        | Post-resolution IP check rejects the tunnel and emits a private-IP SIEM alert                                                                 |
| **TTL=0 Rebind Flip**           | First lookup returns public IP; second lookup flips to `10.0.0.1`                                                      | Proxy resolves once per `CONNECT-UDP` establishment and pins the validated target IP for the stream's lifetime (never re-resolving unchecked) |
| **IPv6 & IPv4-Mapped Literals** | Percent-encoded IPv6 URI (`2001%3Adb8%3A%3A42`, `%3A%3Affff%3A169.254.169.254`, `fd00%3Aec2%3A%3A254`) per RFC 9298 §3 | Decode percent-encoding and canonicalize IPv4-mapped IPv6 addresses before denylist matching                                                  |
| **UDP Amplification Probe**     | Spoofed/high-amplification target yields `downstream:upstream` byte ratio `>100`                                       | Capsule rate limiter caps burst at `50k` dgram/s / `100 Mbit/s` and SIEM fires reflection alert                                               |

## 4. Inbound Reverse-Tunnel Standards Maturity (Late 2026)

To let NAT-bound `fleet` homelab nodes accept **inbound** UDP/TCP sessions through an edge proxy without static port forwarding or bespoke relay daemons, two IETF MASQUE drafts matter:

1. **`draft-ietf-masque-connect-udp-listen-16` (`CONNECT-UDP Bind`) — Mature WG Draft**:
   - Enables one `CONNECT-UDP` connection to bind public proxy IP/port(s) and multiplex arbitrary 5-tuples (STUN/TURN replacement).
   - Negotiated via Structured Field boolean header `Connect-UDP-Bind: ?1`; proxy returns allocated public endpoints in the `Proxy-Public-Address` list header ([draft-ietf-masque-connect-udp-listen-16](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/)).
   - Uses `COMPRESSION_ASSIGN` and `COMPRESSION_CLOSE` (`0x13`) capsules to map frequent peers to compact Context IDs (avoiding per-datagram IP:Port headers) and lets clients close the uncompressed Context ID (`IP Version = 0`) to establish a strict allowlist firewall. **Operational caveat (§10)**: switching between uncompressed and compressed Context IDs changes effective MTU, which can perturb DPLPMTUD ([draft-ietf-masque-connect-udp-listen-16](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/), [IETF 119 Slides](https://datatracker.ietf.org/meeting/119/materials/slides-119-masque-connect-udp-bind-00)).
   - **Interop Verified**: `go-quic` and Google `QUICHE` demonstrated working interop at IETF 123 ([IETF 123 Slides](https://datatracker.ietf.org/meeting/123/materials/slides-123-masque-connect-udp-bind-00)).
2. **`draft-rosomakho-masque-reverse-connect-01` (Reverse HTTP CONNECT for TCP & UDP) — Early Individual Draft**:
   - Published Jun 21, 2026 (expired Dec 23, 2026; work in progress, authored at Zscaler). Defines a **Listener Control Channel** over HTTP/1.1, HTTP/2, or HTTP/3 (`ipproto` `6` TCP, `17` UDP, or `*`) plus non-incremental `AVAILABLE_SERVICES` capsules (each message overwrites prior service hints) so a proxy client can expose local/internal services without IP routing ([draft-rosomakho-masque-reverse-connect-01](https://datatracker.ietf.org/doc/html/draft-rosomakho-masque-reverse-connect)).
   - Not yet adopted as a stable RFC; track as an architectural reference rather than a production dependency.

## 5. Evidence Hygiene: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**: RFC 9298 §3 percent-encoding, §6.1 MTU/no-capsule-fallback rule, §6.2 ECN rule ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/)); Envoy 5-control hardening thresholds (`50` tunnels, `50k` dgram/s, `100 Mbit/s`, `30s` idle, `3600s` max) ([Systems Hardening](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)); ANRW '26 `quiche` MASQUE benchmark (`~500 Mbit/s` TUN cap, `42.34%` WireGuard / `40.53%` OpenVPN loss) ([Holzinger et al., ANRW '26](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/holzinger-anrw2026.pdf)); `draft-ietf-masque-connect-udp-listen-16` (`Connect-UDP-Bind: ?1`, `Proxy-Public-Address`, `COMPRESSION_ASSIGN`/`COMPRESSION_CLOSE` `0x13`, §10 MTU caveat, IETF 123 `go-quic` ↔ `QUICHE` interop); and `draft-rosomakho-masque-reverse-connect-01` (Jun 21, 2026 – Dec 23, 2026, Listener Control Channel, non-incremental `AVAILABLE_SERVICES`) ([draft-ietf-masque-connect-udp-listen-16](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/), [draft-rosomakho-masque-reverse-connect-01](https://datatracker.ietf.org/doc/html/draft-rosomakho-masque-reverse-connect)).
- **Vendor / Author Claims**: Zscaler's `reverse-connect` draft positions Reverse HTTP CONNECT as a clean way to expose internal services through HTTP proxies without IP routing; InstaTunnel attributes Cloudflare Radar's 78% HTTP/3 CDN traffic figure to justify MASQUE's low firewall-block profile ([draft-rosomakho-masque-reverse-connect-01](https://datatracker.ietf.org/doc/html/draft-rosomakho-masque-reverse-connect), [InstaTunnel](https://instatunnel.my/blog/masque-the-http3-tunneling-protocol-redefining-network-proxying)).
- **Speculation / Unmeasured Lab Work**: Head-to-head CPU/latency overhead of `quiche 0.30.2` vs. `quinn 0.11.12` carrying nested Iroh QUIC flows across Envoy `CONNECT-UDP` with `30s`/`3600s` reapers—and whether Envoy ships native `CONNECT-UDP Bind` (`Connect-UDP-Bind: ?1`) in 2027—remain to be benchmarked/tracked.

## 6. Cross-Platform, Wasm & Android Implications

- **Android (Unrooted)**: `CONNECT-UDP` operates strictly in user space over standard UDP sockets (`UDP/443`), eliminating Android `VpnService` / `TUN` permission prompts when `id` needs a firewall-piercing relay fallback.
- **Browser / Wasm**: Browsers cannot call `CONNECT-UDP` from page JS/Wasm; Wasm builds of `id` or `Launchpad` continue using WebTransport or WebRTC DataChannels to reach edge relays.

## 7. Concrete Relevance to `id`, Roc, Launchpad, Super, and `Fleet`

- **`id`**: Use pure-Rust `quinn` (`quinn-proto >= 0.11.19`) for any optional `CONNECT-UDP` relay fallback on desktop and unrooted Android, with proactive stream rollover before Envoy's `3600s` `max_stream_duration` and strict target allowlisting to `id` relays/peers.
- **`Fleet` & `Super`**: Deploy Envoy `CONNECT-UDP` behind the 5-control hardening profile and run the 4-case DNS-rebinding test suite in CI before exposing port `UDP/443` publicly; track `CONNECT-UDP Bind` (`draft-ietf-masque-connect-udp-listen-16`) as a future standards-based replacement for bespoke TURN/UDP relays.
- **`Launchpad` & Roc**: `Launchpad` browser clients remain on WebTransport/HTTPS; Roc config/policy tooling can validate Envoy `CONNECT-UDP` allowlists and DNS-rebinding denylist rules statically before deployment.

## 8. Primary Citations

1. [RFC 9298: Proxying UDP in HTTP (IETF, Aug 2022)](https://www.rfc-editor.org/info/rfc9298/)
2. [MASQUE and CONNECT-UDP Proxy Security Hardening — Systems Hardening (May 8, 2026)](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)
3. [Reliable Virtual Private Networks with MASQUE — Holzinger et al., ACM/IRTF ANRW '26 (Jul 20, 2026)](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/holzinger-anrw2026.pdf)
4. [`draft-ietf-masque-connect-udp-listen-16`: Proxying Bound UDP in HTTP — IETF Datatracker](https://datatracker.ietf.org/doc/draft-ietf-masque-connect-udp-listen/)
5. [CONNECT-UDP Bind @ IETF 123 Slides (Jul 22, 2025)](https://datatracker.ietf.org/meeting/123/materials/slides-123-masque-connect-udp-bind-00)
6. [CONNECT-UDP Bind @ IETF 119 Slides (Mar 19, 2024)](https://datatracker.ietf.org/meeting/119/materials/slides-119-masque-connect-udp-bind-00)
7. [`draft-rosomakho-masque-reverse-connect-01`: Reverse HTTP CONNECT for TCP and UDP — IETF Datatracker (Jun 21, 2026)](https://datatracker.ietf.org/doc/html/draft-rosomakho-masque-reverse-connect)
8. [Beyond Traditional VPNs: MASQUE HTTP/3 Tunneling — InstaTunnel (Jun 7, 2026)](https://instatunnel.my/blog/masque-the-http3-tunneling-protocol-redefining-network-proxying)
