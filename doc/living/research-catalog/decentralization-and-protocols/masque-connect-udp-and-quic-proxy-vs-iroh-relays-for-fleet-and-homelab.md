# MASQUE `CONNECT-UDP` / `quic-proxy-10` vs. Iroh 1.0 Relays for Fleet & Homelab

- **Slug**: `masque-connect-udp-and-quic-proxy-vs-iroh-relays-for-fleet-and-homelab`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b051`
- **Status**: `r2` (promoted from `r1` starter draft)
- **Last Researched**: `2026-12-29`
- **Next Refresh**: `2027-03-29`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [HTTP/3 MASQUE (`RFC 9298`, `RFC 9484`, `draft-ietf-masque-quic-proxy-09`) vs. Iroh 1.0 Relays (2026)](./http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026.md)
- **Related Articles**:
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)
  - [Quinn-rs QUIC Proto Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)

## Executive Summary

**Iroh 1.0** and **IETF MASQUE** (`RFC 9298`, `RFC 9484`, and now **`draft-ietf-masque-quic-proxy-10`** in IETF Working Group Last Call as of `2026-11-02`) solve complementary layers for `developing-today/code` rather than competing head-to-head:

- Use **Iroh 1.0** as the **cryptographic peer-identity mesh** ("dial keys, not IPs") with direct QUIC multipath + NAT traversal and open-source self-hosted relays for peer-to-peer `id` sync, mobile/desktop clients, and browser Wasm endpoints ([Iroh 1.0 Release](https://www.iroh.computer/blog/v1)).
- Use **MASQUE over HTTP/3 (port 443)** as the **egress/ingress IP and UDP transport proxy** for `Fleet` and homelab nodes behind strict corporate/carrier firewalls or when bridging to standard UDP/IP targets that do not speak Iroh ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/), [`draft-ietf-masque-quic-proxy-10`](https://datatracker.ietf.org/doc/draft-ietf-masque-quic-proxy/)).
- **Immediate Operational Deadline (`2026-12-31`)**: Public `n0` relay support for **`iroh v0.35x` terminates on December 31, 2026**—two days from this `r2` review ([Iroh 1.0 Release](https://www.iroh.computer/blog/v1)). Any remaining `iroh 0.35x` dependency in a full workspace checkout must be upgraded to `iroh 1.0` (or pointed exclusively at self-hosted relays) immediately.

## Evidence Classification

### Verified Facts (Primary Sources)

- **MASQUE `CONNECT-UDP` (`RFC 9298`, August 2022)**: Defines UDP proxying over HTTP using the `connect-udp` upgrade token, Extended CONNECT (`:method = CONNECT`, `:protocol = connect-udp`) on HTTP/2 and HTTP/3, URI Templates requiring non-empty `target_host` (percent-encoded IPv6 literals) and `target_port` (`1`–`65535`), and the Capsule Protocol + HTTP Datagrams. Socket lifetime is tied directly to the HTTP request stream; RFC 9298 was subsequently updated by RFC 9484 and RFC 9931 ([RFC 9298](https://www.rfc-editor.org/info/rfc9298/)).
- **MASQUE `CONNECT-IP` (`RFC 9484`, October 19, 2023)**: Published as Proposed Standard updating RFC 9298 to tunnel arbitrary IP packets (L3 VPN / site-to-site / point-to-point) over HTTP/2 and HTTP/3 via Extended CONNECT and Capsule TLV framing (`ADDRESS_ASSIGN`, `ROUTE_ADVERTISEMENT`) ([RFC 9484 History](https://datatracker.ietf.org/doc/rfc9484/history/), [`Kotodian/masque-rs`](https://github.com/Kotodian/masque-rs/blob/main/README.md)).
- **QUIC-Aware Proxying (`draft-ietf-masque-quic-proxy-10`, November 2, 2026)**: Advanced past `-09` to `-10` and entered **IETF MASQUE Working Group Last Call** targeting Proposed Standard ([MASQUE WG](https://datatracker.ietf.org/group/masque/), [`draft-ietf-masque-quic-proxy-10`](https://datatracker.ietf.org/doc/draft-ietf-masque-quic-proxy/)). Defines two modes:
  - **`tunnelled` (default)**: Inner QUIC packets are encapsulated inside the outer HTTP/3 QUIC connection (double encryption, nested congestion control, cumulative MTU shrinkage).
  - **`forwarded` (HTTP/3 only)**: Negotiated via `Proxy-QUIC-Forwarding: ?1` and optional `Proxy-QUIC-Port-Sharing: ?1`. Clients register inner Connection IDs via `REGISTER_CLIENT_CID` / `REGISTER_TARGET_CID` capsules (`ACK_*` / `REJECT_*` replies), proxies assign Virtual Connection IDs (`NEW_CLIENT_VCID` / `NEW_TARGET_VCID` with `Retire Prior To` rotation during migration in `-10`), and short-header packets traverse the proxy using an AES-128 `scramble` transform instead of full re-encapsulation ([IETF 127 Slides](https://datatracker.ietf.org/meeting/127/materials/slides-127-masque-quic-aware-proxying-using-http-00)).
- **Rust MASQUE Ecosystem (`tokio-quiche` vs. `quinn`/`h3`)**: Cloudflare publishes `tokio-quiche` (Tokio async wrapper around sans-IO `quiche` with BoringSSL) with built-in `H3Driver`, `CONNECT`, and `CONNECT-UDP` support powering Cloudflare Privacy Proxy and iCloud Private Relay Proxy B ([Cloudflare Privacy Proxy Client Libraries](https://developers.cloudflare.com/privacy-proxy/reference/client-libraries/)). Open-source upstream `CONNECT-UDP`/`CONNECT-IP` ergonomic API work in `cloudflare/quiche` is tracked in [`cloudflare/quiche#2413`](https://github.com/cloudflare/quiche/issues/2413), while community prototypes like [`Kotodian/masque-rs`](https://github.com/Kotodian/masque-rs/blob/main/README.md) pair `quiche` + `tun-rs` (`CAP_NET_ADMIN` for `CONNECT-IP`).
- **Iroh 1.0 Stability & Relay Sunset (`2026-06-15`)**: Iroh `1.0` locks wire and API stability across Rust, Python, Node.js, Swift, Kotlin, and Wasm, implementing QUIC multipath, QUIC NAT traversal, local-first discovery, connection hooks, and pluggable custom transports (BLE, WiFi Aware, Tor). Its public `n0` relay schedule terminates **`v0.35x` public relays on December 31, 2026** (`v0.9x` and `v1.0.0-rcX` ended September 30, 2026; `v1.0` is supported until EOL, with rate-limited relayed traffic) ([Iroh 1.0 Release](https://www.iroh.computer/blog/v1), [Iroh 0.35 Prepping for 1.0](https://www.iroh.computer/blog/iroh-0-35-prepping-for-1-0)).

### Vendor Claims

- Iroh reports that public relays observed over 200 million endpoints created in a 30-day window and that **~95% of transferred data** typically passes directly peer-to-peer without cloud relay egress ([Iroh 1.0 Release](https://www.iroh.computer/blog/v1)).
- Cloudflare reports that `tokio-quiche` handles millions of HTTP/3 requests per second in production across its Privacy Proxy / Oxy fleet ([Cloudflare Privacy Proxy Client Libraries](https://developers.cloudflare.com/privacy-proxy/reference/client-libraries/)).

### Speculation & Unverified Local Assumptions

- Throughput, tail latency, and PMTU/DPLPMTUD behavior comparing `tokio-quiche` (BoringSSL) vs. pure-Rust `quinn`/`h3` for `CONNECT-UDP` and `quic-proxy-10` forwarded mode have **not** yet been benchmarked on `Fleet` or homelab links.
- **Honest `iroh 0.35x` Audit Scope Note**: This `r2` promotion was authored in a docs-only sparse checkout where `Cargo.toml`/`Cargo.lock` trees are not materialized locally. The mandatory pre-`2026-12-31` verification command (`rg "iroh.*0\.35" --glob "Cargo.*"` across a full checkout) remains a required CI/integrator gate.

## Architecture & Transport Boundary Matrix

| Dimension                                | Iroh 1.0 (QUIC Multipath + Relays)                          | MASQUE `CONNECT-UDP` (`RFC 9298`)                                                 | MASQUE `CONNECT-IP` (`RFC 9484`)                                | MASQUE `quic-proxy-10` Forwarded Mode                                       |
| ---------------------------------------- | ----------------------------------------------------------- | --------------------------------------------------------------------------------- | --------------------------------------------------------------- | --------------------------------------------------------------------------- |
| **Addressing Model**                     | Cryptographic Node ID (Ed25519 key)                         | HTTP/3 proxy URL + `target_host:target_port`                                      | HTTP/3 proxy URL + L3 TUN CIDR/routes                           | HTTP/3 proxy + registered QUIC CIDs / VCIDs                                 |
| **Direct P2P / Hole-Punching**           | Yes (QUIC NAT traversal + multipath; relay fallback only)   | No (always transits proxy)                                                        | No (always transits proxy)                                      | No (proxy-assisted QUIC forwarding/chaining)                                |
| **Double Encryption / MTU Penalty**      | None on direct path; single relay hop on fallback           | High when proxying inner QUIC (`tunnelled` mode)                                  | High (outer QUIC + inner IP/TCP/QUIC + TUN overhead)            | Eliminated for short-header packets via AES-128 `scramble`                  |
| **Browser / Wasm Support**               | Native (`iroh` compiles to Wasm; WebSocket relays)          | Limited (browser Fetch/WebTransport cannot open raw Extended CONNECT UDP tunnels) | No (requires L3 TUN + `CAP_NET_ADMIN`)                          | Native clients/proxies only                                                 |
| **Best Role in `developing-today/code`** | Default peer mesh for `id`, mobile, Wasm, and homelab nodes | Firewall-traversal UDP egress (`443/udp`) for `Fleet`                             | Site-to-site / homelab L3 overlay when WireGuard UDP is blocked | High-throughput chained QUIC proxies once `tokio-quiche`/`quinn` land `-10` |

## Failure Modes & Verification Plan (Answering Open Questions #1 & #2)

1. **`iroh 0.35x` Sunset Gate (Immediate — Before `2026-12-31`)**:
   - Run `git grep -E 'iroh.*0\.(35|9)' -- 'Cargo.toml' 'Cargo.lock' '**/Cargo.toml' '**/Cargo.lock'` on a full checkout of `developing-today/code`.
   - Confirm zero crates pin `iroh 0.35x` or `0.9x`, and verify self-hosted relay fallback URLs are configured for production `Fleet` and `id` nodes so rate limits on public `n0` relays never stall traffic.
2. **Rust MASQUE Benchmark (`tokio-quiche` vs. `quinn`/`h3`)**:
   - Measure 1 Gbps and 10 Gbps UDP throughput, CPU/packet overhead, and 1200-byte vs. 1452-byte payload fragmentation across `tunnelled` `CONNECT-UDP` (`tokio-quiche` with BoringSSL vs. pure-Rust `quinn`+`h3`), explicitly testing BoringSSL cross-compilation friction in Nix/Android builds vs. `rustls`/`aws-lc-rs`.
3. **Failure Modes to Guard Against**:
   - **Nested congestion control collapse**: Proxying inner QUIC inside `tunnelled` `CONNECT-UDP` without HTTP Datagrams (`RFC 9297`) or `quic-proxy-10` forwarded mode causes TCP-over-TCP-style meltdown under packet loss.
   - **Port-sharing fate-sharing**: Enabling `Proxy-QUIC-Port-Sharing: ?1` conserves proxy ephemeral ports but risks cross-tenant IP/port rate-limiting or reputation fate-sharing on target servers.

## Concrete Relevance to `developing-today/code`

- **`id`**: Keep **Iroh 1.0** as the canonical cryptographic peer transport across Rust, Wasm, Swift, and Kotlin clients; complete the `iroh 0.35x` audit before `2026-12-31` and pair with self-hosted relays ([Iroh 1.0 Self-Hosted Relays](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)).
- **Roc**: Roc apps and ROC Arcade multiplayer hosts that communicate via `id`'s host-managed Iroh transport inherit Wasm and mobile NAT traversal automatically without exposing raw MASQUE socket plumbing to pure Roc code.
- **Launchpad**: Launchpad edge Workers/Containers sit cleanly on HTTP/3 port 443; MASQUE `CONNECT-UDP` is the right boundary when edge-adjacent services need controlled UDP egress through Cloudflare Privacy Proxy infrastructure without exposing origin IPs.
- **Super**: Super's fleet policy layer should separate **identity-addressed mesh traffic** (Iroh 1.0 + self-hosted relays) from **corporate-firewall/egress-constrained UDP/IP tunneling** (MASQUE `RFC 9298`/`9484`), auditing `iroh` crate floors across all managed services.
- **Fleet**: Primary consumer of both stacks—run self-hosted Iroh 1.0 relays on `Fleet` edge nodes for `id` peers, and evaluate `tokio-quiche` vs. `quinn`/`h3` MASQUE proxies for homelab-to-`Fleet` UDP/IP traversal where direct UDP/WireGuard is blocked.

## Primary Sources

- [RFC 9298: Proxying UDP in HTTP](https://www.rfc-editor.org/info/rfc9298/)
- [RFC 9484 History: Proxying IP in HTTP (IETF Datatracker)](https://datatracker.ietf.org/doc/rfc9484/history/)
- [`draft-ietf-masque-quic-proxy-10`: QUIC-Aware Proxying Using HTTP](https://datatracker.ietf.org/doc/draft-ietf-masque-quic-proxy/)
- [IETF 127 MASQUE Slides (`draft-ietf-masque-quic-proxy-10`)](https://datatracker.ietf.org/meeting/127/materials/slides-127-masque-quic-aware-proxying-using-http-00)
- [IETF MASQUE Working Group Status](https://datatracker.ietf.org/group/masque/)
- [Cloudflare Privacy Proxy Client Libraries (`tokio-quiche`)](https://developers.cloudflare.com/privacy-proxy/reference/client-libraries/)
- [`cloudflare/quiche#2413` (`CONNECT-UDP` / `CONNECT-IP`)](https://github.com/cloudflare/quiche/issues/2413)
- [`Kotodian/masque-rs` README](https://github.com/Kotodian/masque-rs/blob/main/README.md)
- [Iroh 1.0 Release Blog (`2026-06-15`)](https://www.iroh.computer/blog/v1)
- [Iroh v0.35 — Prepping for 1.0](https://www.iroh.computer/blog/iroh-0-35-prepping-for-1-0)
