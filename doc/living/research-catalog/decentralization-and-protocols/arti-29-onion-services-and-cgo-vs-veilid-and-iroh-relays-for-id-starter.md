# Arti 2.9 Onion Services & CGO vs Veilid Private Routes and Iroh Relays for `id` (Starter Draft)

- **Slug**: `arti-29-onion-services-and-cgo-vs-veilid-and-iroh-relays-for-id-starter`
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter draft — queued for `r2` latency & Android embedding test)
- **Created**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related Articles**:
  - [Arti 1.4.6–2.9.0 Rust Tor, CGO, Conflux & Relay Milestone](./arti-14-to-29-2025-2026-rust-tor-cgo-conflux-onion-services-and-relay-milestone-2026.md)
  - [Veilid 0.5–0.6 Rust Onion-Routed P2P & Private Routes](./veilid-05-to-06-2025-2026-rust-onion-routed-p2p-private-routes-dht-vld1-ml-dsa-and-iroh-hybrid-2026.md)
  - [Yggdrasil 0.5.15 Ironwood IPv6 Mesh & Security Hardening](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md)

## Research Questions for `r2`

1. **Latency & Anonymity Matrix**: Benchmark Arti `2.9+` Onion Services v3 (with Conflux & CGO) vs. Veilid private routes vs. Iroh relays for `id` control-plane discovery and homelab out-of-band SSH rescue.
2. **Android Binary Footprint**: Measure APK size and battery overhead of embedding `arti-client` in a Rust/Android library compared to Iroh's QUIC stack.
3. **Hybrid Transport Routing**: Design a policy in `id` that uses Arti/Veilid for metadata-sensitive bootstrap and Iroh direct QUIC for bulk `iroh-blobs` sync.
