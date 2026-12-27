# MASQUE `CONNECT-UDP` Envoy Hardening & Cloudflare Mesh for `Fleet` (Starter)

- **Slug**: `masque-connect-udp-envoy-hardening-and-cloudflare-mesh-for-fleet-starter`
- **Lane**: `decentralization-and-protocols` (`lane2-b063`)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-02-24`
- **Parent Research**: [HTTP/3 MASQUE, Cloudflare Privacy Proxy, Cloudflare Mesh & Envoy Hardening (Late 2026 Refresh)](./http3-masque-cloudflare-privacy-proxy-mesh-and-envoy-hardening-late-2026-refresh.md)

## Goal

Define a concrete deployment split for `Fleet` and homelab networking between **Cloudflare Mesh** (headless `warp-cli` bidirectional L3/L4 with HA CIDR routes) and a hardened self-hosted **Envoy HTTP/3 `CONNECT-UDP`** egress proxy for Iroh/QUIC fallback behind restrictive firewalls.

## Open Questions & Next Steps

- [ ] Test headless `warp-cli` HA CIDR failover between two homelab Linux nodes under Cloudflare Mesh.
- [ ] Codify the 5-control Envoy `CONNECT-UDP` config (mTLS/Bearer auth, proxy-side DNS + metadata/RFC1918 denylist, `50` tunnel / `50k` dgram/s caps, `30s` idle / `3600s` max reaper, SIEM reflection alert).
- [ ] Compare latency and NAT-migration recovery of Iroh direct QUIC vs. Envoy MASQUE `CONNECT-UDP` on mobile cellular handoffs.
