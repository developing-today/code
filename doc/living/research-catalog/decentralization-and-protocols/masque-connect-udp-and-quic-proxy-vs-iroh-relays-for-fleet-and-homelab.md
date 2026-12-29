# Starter Draft: MASQUE `CONNECT-UDP` / `quic-proxy-09` vs. Iroh 1.0 Relays for Fleet & Homelab

- **Slug**: `masque-connect-udp-and-quic-proxy-vs-iroh-relays-for-fleet-and-homelab`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Batch**: `lane2-b051`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [HTTP/3 MASQUE (`RFC 9298`, `RFC 9484`, `draft-ietf-masque-quic-proxy-09`) vs. Iroh 1.0 Relays (2026)](./http3-masque-rfc9298-rfc9484-quic-proxy-vs-iroh-relays-2026.md)
- **Related Articles**:
  - [Iroh 1.0 Self-Hosted Relays & Always-On Mesh Peer for `id`](./iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id.md)
  - [Quinn-rs QUIC Proto Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)

## Evaluation Scope

Define the transport boundary between **Iroh 1.0** (cryptographic Node-ID mesh) and **MASQUE** (`RFC 9298` / `RFC 9484` over HTTP/3 port 443) for **Fleet** and **homelab** egress/ingress, and verify zero remaining `iroh 0.35x` pins ahead of the **December 31, 2026** public relay sunset.

## Open Questions to Verify in Next Pass

1. **Rust MASQUE Implementations**: Benchmark `quiche` (`tokio-quiche` / Cloudflare) vs. `quinn`/`h3` MASQUE `CONNECT-UDP` throughput and MTU handling.
2. **`iroh 0.35` Audit**: Confirm all `developing-today/code` crates have migrated past `0.35x` to `iroh 1.0` before Dec 31, 2026.
