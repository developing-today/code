# Starter Draft: Yggdrasil `0.5.15+` (Ironwood IPv6 Mesh) vs. Reticulum & KubeSpan for Homelab Rescue

- **Slug**: `yggdrasil-0515-ironwood-ipv6-mesh-vs-reticulum-and-kubespan-for-homelab-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (Starter Draft)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Related Items**: [`yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md`](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)
- **Tracking**: `Refs #20785`

## Goal

Test Yggdrasil `0.5.15+` (`?maxbackoff=5s`, QUIC/WSS `?sni=`, 1 MB queue cap) as a zero-coordinator encrypted IPv6 rescue mesh alongside KubeSpan/WireGuard and Reticulum on our homelab Threadripper cluster and remote `Fleet` nodes.

## Open Questions for `r2` Promotion

1. What is the latency stretch and CPU overhead of Yggdrasil QUIC peering vs. direct WireGuard on our NixOS nodes?
2. Does `?sni=` over QUIC/WSS reliably punch through restrictive hotel/mobile NATs where UDP WireGuard is blocked?
3. How should SSH/mTLS authenticate peers on top of Yggdrasil IPv6 addresses to avoid relying on `/64` prefix uniqueness?
