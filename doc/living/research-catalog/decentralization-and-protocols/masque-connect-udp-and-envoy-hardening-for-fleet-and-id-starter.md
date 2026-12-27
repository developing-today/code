# MASQUE CONNECT-UDP & Envoy Hardening for `fleet` and `id` (Starter Draft)

- **Slug**: `masque-connect-udp-and-envoy-hardening-for-fleet-and-id-starter`
- **Category**: HTTP/3 Relay Architecture & Edge Security
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [MASQUE (`CONNECT-UDP` RFC 9298, `CONNECT-IP` RFC 9484) & HTTP/3 Tunneling (2026)](./masque-connect-udp-rfc9298-connect-ip-rfc9484-and-http3-tunneling-2026.md)
  - [Quinn (`quinn-rs`) QUIC Protocol Transport for Iroh & HTTP/3](./quinn-rs-quic-proto-transport-for-iroh-and-http3-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Deploying a hardened Envoy `connect-udp` (`RFC 9298`) ingress in front of `fleet` / `super` clusters gives `id` native Rust/Android clients a standards-compliant UDP/443 relay fallback without requiring root `TUN` interfaces or custom relay daemons.

## Open Questions & Prototype Plan

1. Benchmark `quiche` vs. `quinn` (`noq`) `CONNECT-UDP` datagram overhead when carrying inner Iroh QUIC flows with `idle_timeout: 30s` and `max_stream_duration: 3600s`.
2. Validate Envoy's proxy-side DNS resolution + post-resolution RFC1918/metadata denylist (`169.254.169.254`, `fd00:ec2::254`) against DNS-rebinding test cases.
3. Track `draft-rosomakho-masque-reverse-connect-00` and `CONNECT-UDP-Listen` maturity for inbound homelab-to-edge reverse tunnels.
