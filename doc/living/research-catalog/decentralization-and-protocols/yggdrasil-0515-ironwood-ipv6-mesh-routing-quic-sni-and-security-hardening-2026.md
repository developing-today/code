# Yggdrasil Network (`0.5.12`–`0.5.15+`, 2025–2026): Ironwood IPv6 Compact Routing, QUIC/SNI & Mesh Hardening

- **Slug**: `yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`yggdrasil-0515-ironwood-ipv6-mesh-vs-reticulum-and-kubespan-for-homelab-starter.md`](./yggdrasil-0515-ironwood-ipv6-mesh-vs-reticulum-and-kubespan-for-homelab-starter.md), [`reticulum-rns-10-and-lxmf-rust-ecosystem-2025-2026-cryptographic-mesh-500-byte-mtu-and-four-rust-engines-2026.md`](./reticulum-rns-10-and-lxmf-rust-ecosystem-2025-2026-cryptographic-mesh-500-byte-mtu-and-four-rust-engines-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

Yggdrasil (`yggdrasil-network/yggdrasil-go`, LGPLv3 with linking exception) is an end-to-end encrypted, self-arranging global IPv6 mesh network that assigns every node a stable cryptographic IPv6 address derived from its public key and routes packets across arbitrary peer topologies using **Ironwood** compact spanning-tree + Bloom-filter routing ([GitHub Releases](https://github.com/yggdrasil-network/yggdrasil-go/releases), [Debian Sid `0.5.15`](https://debian.pkgs.org/sid/debian-main-arm64/golang-github-yggdrasil-network-yggdrasil-go-dev_0.5.15-1_all.deb.html)). Across its `0.5.12`–`0.5.15+` releases through October 2026, Yggdrasil focused heavily on routing stability, DoS resilience, and transport hardening: rejecting incomplete/looping ancestry to prevent disjoint trees, jointly minimizing link cost and remaining tree distance, capping packet queues and admin-socket reads at **1 MB**, rejecting **low-order and identity-point public keys**, fixing blocking QUIC listeners with a 5-second stream-open timeout, and adding proper TLS SNI (`?sni=`) support on QUIC and secure WebSocket peers ([GitHub Releases](https://github.com/yggdrasil-network/yggdrasil-go/releases)).

## Architecture & 2025–2026 Hardening

1. **Ironwood Compact Spanning-Tree & Bloom-Filter Routing**:
   - Ironwood builds a latency-weighted spanning tree and propagates compact Bloom filters for off-tree lookups ([Zen Protocol Docs, Nov 2026](https://github.com/robertostrowskijagoda/Zen/blob/main/docs/PROTOCOL.md), [GitHub Releases](https://github.com/yggdrasil-network/yggdrasil-go/releases)).
   - **2025–2026 Routing Fixes**: Parent selection now requires a larger cost-benefit threshold to prevent tree oscillation, rejects incomplete or looping ancestry (which previously caused disjoint trees), minimizes both link cost and remaining tree distance so direct peers aren't bypassed for indirect paths, periodically repropagates Bloom filters, cleans stale Bloom bits, and throttles repeated lookups ([GitHub Releases](https://github.com/yggdrasil-network/yggdrasil-go/releases)).
2. **Cryptographic & DoS Hardening**:
   - **Low-order and identity-point public keys** are now explicitly rejected.
   - Packet queues are capped at **1 MB** (preventing unbounded memory growth under adversarial/bursty load), admin socket reads are capped at **1 MB / 10 seconds**, and invalid private-key lengths fail cleanly at startup rather than panicking.
3. **QUIC, WSS & Mobile Peering**:
   - QUIC listeners no longer block incoming peers while waiting for a stream open (5-second timeout enforced); both QUIC and secure WebSocket (`wss://`) transports send TLS SNI and honor `?sni=`.
   - Peering `?maxbackoff=` can now be tuned down to **5 seconds** (previously 30s) for faster homelab/mobile reconnects, and mobile bindings now apply `GroupPassword`, `NodeInfo`, and `NodeInfoPrivacy` ([GitHub Releases](https://github.com/yggdrasil-network/yggdrasil-go/releases)).

## Design Trade-Offs & Failure Modes

| Dimension            | Yggdrasil (`0.5.15+`, Ironwood)                                      | Tailscale / WireGuard (`KubeSpan`) | Reticulum (`RNS`)                                    |
| :------------------- | :------------------------------------------------------------------- | :--------------------------------- | :--------------------------------------------------- |
| Coordination         | Zero central coordination server (pure mesh)                         | Control plane / discovery server   | Zero central coordination (delay-tolerant, 500B MTU) |
| Interface            | Standard OS TUN IPv6 (`200::/7` + `300::/64` subnets)                | IPv4/IPv6 WireGuard TUN            | Custom cryptographic transport (non-IP)              |
| Throughput & latency | Spanning-tree stretch can add hops vs. direct WireGuard              | Direct 1-hop UDP (DERP fallback)   | Low-bandwidth RF/LoRa/serial + IP                    |
| Key/address security | Static key-bound IPv6; `300::/64` prefix brute-force caveat (`#779`) | Rotating Noise keys + ACLs         | Cryptographic destination hashes                     |

### Key Failure Modes

- **Routing Stretch & Tree Churn**: Even with 2026 cost + tree-distance fixes, compact spanning-tree routing can take higher-latency multi-hop paths than direct WireGuard unless nodes peer directly.
- **`300::/64` Prefix Collision Caveat**: Historically noted (`#779`), truncating public keys into a `/64` routed subnet has lower collision resistance than full 256-bit keys, so critical services should still authenticate peers at the application/TLS/Noise layer ([Issue #779](https://github.com/yggdrasil-network/yggdrasil-go/issues/779)).
- **Platform Packaging Friction**: Windows 11 MSI installers hit WiX/packaging regressions (`#1288`), and an official App Store iOS release has lagged (`#1025`), while Linux/Debian (`0.5.15` in sid) and Android remain well-supported ([Issue #1288](https://github.com/yggdrasil-network/yggdrasil-go/issues/1288), [Debian Sid](https://debian.pkgs.org/sid/debian-main-arm64/golang-github-yggdrasil-network-yggdrasil-go-dev_0.5.15-1_all.deb.html)).

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - `0.5.12`–`0.5.15+` (2025–Oct 2026) added 1 MB packet-queue caps, 1 MB/10s admin-socket limits, low-order public-key rejection, non-blocking QUIC listeners (5s stream timeout), QUIC/WSS `?sni=`, `?maxbackoff=5s`, and Ironwood ancestry/Bloom-filter fixes ([GitHub Releases](https://github.com/yggdrasil-network/yggdrasil-go/releases)).
- **Gaps**:
  - Benchmark Yggdrasil QUIC vs. WireGuard/KubeSpan throughput and CPU overhead on our Threadripper homelab and remote `Fleet` nodes.

## Cross-Platform, Wasm & Android Implications

- Runs as an OS TUN daemon on Linux, macOS, Windows, BSD, and Android (via mobile Go bindings), not in browser `wasm32` (browsers lack raw TUN interfaces, though `wss://` peering exists for relays).

## Relevance to `developing-today/code`

- **Zero-Coordinator Fallback Mesh for `Fleet` & Homelab**: Yggdrasil provides a zero-control-plane, always-on encrypted IPv6 rescue/admin overlay alongside KubeSpan/Tailscale—especially attractive because `?maxbackoff=5s` and QUIC/WSS `?sni=` traverse restrictive NATs and firewalls cleanly.
- **Next Action**: See starter evaluation [`yggdrasil-0515-ironwood-ipv6-mesh-vs-reticulum-and-kubespan-for-homelab-starter.md`](./yggdrasil-0515-ironwood-ipv6-mesh-vs-reticulum-and-kubespan-for-homelab-starter.md).

## Primary Sources

- [Releases · yggdrasil-network/yggdrasil-go (through Oct 24, 2026)](https://github.com/yggdrasil-network/yggdrasil-go/releases)
- [Debian Sid Package `golang-github-yggdrasil-network-yggdrasil-go-dev 0.5.15-1`](https://debian.pkgs.org/sid/debian-main-arm64/golang-github-yggdrasil-network-yggdrasil-go-dev_0.5.15-1_all.deb.html)
- [Yggdrasil Issue #779 — `/64` subnet prefix security note](https://github.com/yggdrasil-network/yggdrasil-go/issues/779)
- [Yggdrasil Issue #1288 — Windows 11 MSI note](https://github.com/yggdrasil-network/yggdrasil-go/issues/1288)
