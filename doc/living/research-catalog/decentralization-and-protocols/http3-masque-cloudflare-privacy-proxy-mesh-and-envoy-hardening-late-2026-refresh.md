# HTTP/3 MASQUE, Cloudflare Privacy Proxy, Cloudflare Mesh & Envoy Hardening (Late 2026 Refresh)

- **Slug**: `http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh`
- **Lane**: `decentralization-and-protocols` (`lane2-b063`)
- **Status**: `r2` (refreshed; updates [`masque-connect-udp-rfc9298-connect-ip-rfc9484-and-http3-tunneling-2026.md`](./masque-connect-udp-rfc9298-connect-ip-rfc9484-and-http3-tunneling-2026.md))
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related**:
  - [MASQUE `CONNECT-UDP` Envoy Hardening & Cloudflare Mesh for `Fleet` (Starter)](./masque-connect-udp-envoy-hardening-and-cloudflare-mesh-for-fleet-starter.md)
  - [Prior baseline: MASQUE `CONNECT-UDP` (RFC 9298) & `CONNECT-IP` (RFC 9484)](./masque-connect-udp-rfc9298-connect-ip-rfc9484-and-http3-tunneling-2026.md)
  - [Cloudflare `quiche` 0.26–0.30.2 & Pingora](./cloudflare-quiche-026-to-0302-boring5-pq-zero-copy-datagrams-and-ffi-hardening-2026.md)
  - [STATUS-lane2-b063](../STATUS-lane2-b063.md)

## Executive Summary (What Changed in Late 2026)

This refresh updates our earlier RFC 9298 / RFC 9484 baseline with late-2026 operational reality across **Cloudflare Privacy Proxy**, **Cloudflare Mesh** (formerly WARP Connector), and self-hosted **Envoy HTTP/3 `CONNECT-UDP` hardening**:

- **Cloudflare Privacy Proxy** (docs updated Dec 11, 2026) is Cloudflare's Enterprise-managed MASQUE forward proxy (`CONNECT` and `CONNECT-UDP` over HTTP/2 and HTTP/3) offering single-hop and double-hop deployments, Privacy Pass token auth, and geolocation preservation—powering Microsoft Edge Secure Network and serving as a second-hop relay for iCloud Private Relay ([Cloudflare Privacy Proxy Docs](https://developers.cloudflare.com/privacy-proxy/)).
- **Cloudflare Mesh** (docs updated Oct 12, 2026; formerly WARP Connector) standardizes headless Linux `warp-cli` bidirectional L3/L4 private networking with source IP preservation, HA CIDR routes, and Gateway policies ([Cloudflare Mesh Docs](https://developers.cloudflare.com/learning-paths/replace-vpn/connect-private-network/cloudflare-mesh/)).
- **Self-hosted MASQUE security baseline** (May 2026): Production Envoy `CONNECT-UDP` deployments require five concrete defenses—HTTP/3-layer auth + tenant header propagation, proxy-side DNS resolution with metadata/RFC1918 denylists, two-tier capsule/tunnel rate limits, aggressive idle reapers (`30s` idle / `3600s` max), and SIEM reflection/token-stuffing alerts ([MASQUE & CONNECT-UDP Proxy Security Hardening](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)).

## Architecture & Deployment Patterns

### 1. Cloudflare Privacy Proxy (MASQUE Forward Proxy)

- **Protocol**: Proxies TCP (`HTTP CONNECT`) and UDP (`CONNECT-UDP`) over HTTP/2 and HTTP/3 on Cloudflare's global edge ([Cloudflare Privacy Proxy Docs](https://developers.cloudflare.com/privacy-proxy/)).
- **Single-hop vs. Double-hop**:
  - _Single-hop_: Cloudflare handles authentication, proxying, and egress directly.
  - _Double-hop_: Operator runs a first-hop proxy to authenticate users, then relays through Cloudflare's second-hop proxy so no single party sees both user identity and destination.
- **Privacy Pass & Geolocation**: Production deployments authenticate via Privacy Pass tokens (unlinkable per-request tokens) while preserving coarse geolocation accuracy without exposing client IPs. Companion product **Cloudflare OHTTP Relay** (formerly Privacy Gateway) covers request-level Oblivious HTTP privacy ([Cloudflare Privacy Proxy Docs](https://developers.cloudflare.com/privacy-proxy/)).
- **Availability**: Enterprise-only managed service (requires sales engagement; not self-serve on Free/Pro plans).

### 2. Cloudflare Mesh (Bidirectional Private L3/L4 Networking)

- **Role**: Replaces traditional VPNs for site-to-site, client-to-client, and long-lived TCP workloads (database replication, RDP, ERP) where **source IP preservation** and bidirectional initiation matter ([Cloudflare Mesh Docs](https://developers.cloudflare.com/learning-paths/replace-vpn/connect-private-network/cloudflare-mesh/)).
- **Operations**: Runs headless `warp-cli` (Cloudflare One Client) on Linux nodes, supports HA CIDR routes across multiple nodes, and integrates with Gateway network policies and optional TLS decryption alongside Cloudflare Tunnel (`cloudflared`).

### 3. Hardening Self-Hosted Envoy `CONNECT-UDP` Proxies

An unhardened MASQUE proxy simultaneously acts as a UDP DDoS reflector, covert exfiltration channel, and SSRF pivot. The May 2026 Envoy hardening guide defines five mandatory controls ([MASQUE & CONNECT-UDP Proxy Security Hardening](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)):

1. **HTTP/3-layer auth on tunnel establishment**: Require `Authorization: Bearer <tenant-token>` or mTLS on `:method=CONNECT :protocol=connect-udp` (`/.well-known/masque/udp/<host>/<port>/`) and propagate `x-tenant` for downstream policy/audit logs.
2. **Proxy-side DNS resolution + egress allowlist**: Deny cloud metadata (`169.254.169.254`, `fd00:ec2::254`), RFC 1918, and link-local ranges _after_ resolving the target FQDN at the proxy (preventing DNS-rebinding/private-IP bypasses of FQDN allowlists).
3. **Two-tier rate limits**: Rate-limit HTTP/3 capsules (`local_ratelimit`) and cap concurrent tunnels per tenant (`admission_control`). Recommended baseline: **50 concurrent tunnels/tenant**, **50k datagrams/sec**, **100 Mbit/s** sustained.
4. **Idle-tunnel reaper**: Because UDP tunnels do not naturally FIN/close, enforce `idle_timeout: 30s` and `max_stream_duration: 3600s` to force periodic re-authentication and break long-lived covert channels.
5. **Wire-level SIEM shape detection**: Alert on `>10x` 30-day p95 datagram rate, `downstream:upstream` byte ratio `>100` (reflection indicator), target resolving to private IP, or `>100/min` unauthenticated `CONNECT-UDP` requests from one IP.

## Trade-Offs & Failure Modes

| Option                           | Strengths                                                                          | Key Constraints / Risks                                                            |
| -------------------------------- | ---------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------- |
| **Cloudflare Privacy Proxy**     | Global edge anycast, Privacy Pass, double-hop unlinkability, HTTP/3 `CONNECT-UDP`  | Enterprise-only contract; not self-serve for indie/homelab deployments             |
| **Cloudflare Mesh (`warp-cli`)** | Bidirectional L3/L4, source-IP preservation, HA CIDR routes, Gateway ACLs          | Centralized Cloudflare Zero Trust control plane; Linux headless node dependency    |
| **Self-hosted Envoy MASQUE**     | Full control over `CONNECT-UDP` egress policy, mTLS/tenant auth, no vendor lock-in | High abuse surface if misconfigured (reflection, SSRF to metadata IPs, idle leaks) |

- **Evidence vs. speculation**: Cloudflare Privacy Proxy features/availability (Dec 11, 2026), Cloudflare Mesh naming/capabilities (Oct 12, 2026), and Envoy hardening thresholds (May 8, 2026) are verified from primary docs and technical guidance. Whether Cloudflare opens self-serve MASQUE egress on Workers/Pro tiers remains unannounced.

## Cross-Platform, Wasm & Android Implications

- **Mobile / Android**: HTTP/3 `CONNECT-UDP` gracefully survives Wi-Fi <-> cellular NAT rebinding via QUIC connection migration, making MASQUE markedly more resilient than legacy HTTP/1.1 or TCP VPN tunnels on Android.
- **Browser / Wasm**: Browsers cannot open raw MASQUE `CONNECT-UDP` tunnels from page JS directly (they use WebTransport/HTTP/3 instead), whereas OS-level clients (Android, desktop Rust/Go) and browsers' built-in proxy stacks (Edge Secure Network, Safari/iCloud Private Relay) use MASQUE natively.

## Concrete Relevance to Our Projects

- **`Fleet` & Homelab**: Use **Cloudflare Mesh** for bidirectional site-to-site / homelab-to-cloud L3/L4 traffic where source IP preservation matters, and reserve **self-hosted Envoy `CONNECT-UDP`** (with the 5-control hardening profile) if we expose an HTTP/3 UDP relay for Iroh/QUIC nodes behind restrictive corporate firewalls.
- **`id`**: Double-hop Privacy Proxy + Privacy Pass illustrates the exact separation-of-trust pattern needed if `id` ever offers an optional IP-hiding relay tier alongside Iroh relays.

## Citations

- [Cloudflare Privacy Proxy Documentation (updated Dec 11, 2026)](https://developers.cloudflare.com/privacy-proxy/)
- [Connect with Cloudflare Mesh — Cloudflare Learning Paths (updated Oct 12, 2026)](https://developers.cloudflare.com/learning-paths/replace-vpn/connect-private-network/cloudflare-mesh/)
- [MASQUE and CONNECT-UDP Proxy Security Hardening (May 8, 2026)](https://www.systemshardening.com/articles/network/masque-connect-udp-proxy-security/)
