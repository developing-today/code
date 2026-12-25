# Slack Nebula `v1.12` vs. Yggdrasil and Headscale for Homelab & `fleet` — Starter Draft

- **Lane**: Lane 2 — Decentralization & Protocols (`decentralization-and-protocols`)
- **Stage**: `r1` (Starter Draft)
- **Deep Dive**: [slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md](./slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md)
- **Related Program**: Research Library (`#20785`)

## Scope

Quick comparison of **Slack Nebula `v1.12.0` (+ Dec 2026 `Noise_IX1+mlkem` PQ trunk)** against [Yggdrasil `0.5.15`](./yggdrasil-0515-ironwood-ipv6-mesh-routing-quic-sni-and-security-hardening-2026.md) and [Headscale](../protocols-standards/headscale-custom-derp-vs-tailscale-peer-relays.md) for homelab and `fleet` mesh networking.

## Key Takeaways

- **`v1.12.0` Highlights**: Opt-in Linux TUN TSO/USO + UDP GSO/GRO offloads + 128-packet `sendmmsg` batching, CGO-free Go FIPS 140-3, `nebula ctl` + HTTP `/v1/identity` local API, Android 11+ netlink LAN discovery fix (`v1.11.2`), and Dec 2026 `Noise_IX1+mlkem` + `MLKEM1024_MLDSA87` trunk work ([slackhq/nebula Releases](https://github.com/slackhq/nebula/releases), [slackhq/nebula](https://github.com/slackhq/nebula)).
- **Security Floor**: Always deploy `v1.11.1+` / `v1.12.0+` to pick up `CVE-2025-62820`, `GHSA-69x3-g4r3-p962`, and IPv6 firewall protocol-bypass fixes.
- **Next Step**: Read [slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md](./slack-nebula-197-to-1120-tun-udp-offloads-fips140-3-and-dec-2026-pq-mlkem-2026.md) for the full release log, MTU/offload caveats, and PQ handshake notes.
