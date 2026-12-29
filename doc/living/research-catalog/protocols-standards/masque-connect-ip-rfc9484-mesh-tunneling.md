# MASQUE `CONNECT-IP` (RFC 9484) — Proxying IP Packets Over HTTP/3

- **Slug**: `masque-connect-ip-rfc9484-mesh-tunneling`
- **Category**: `protocols-standards`
- **Lane**: `lane-2` (`decentralization-and-protocols`)
- **Status**: `starter-draft` (`r1`)
- **Last Researched**: `2026-12-21`
- **Next Refresh**: `2027-01-21`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [HTTP/3 Datagrams (RFC 9297) & MASQUE `CONNECT-UDP` (RFC 9298)](./rfc9297-rfc9298-http3-datagrams-masque-connect-udp.md)
  - [Multi-Transport Carriers & Asymmetric Routing](../topics-concepts/multi-transport-carriers.md)

## Overview

**RFC 9484 (`CONNECT-IP`)** extends MASQUE from UDP port proxying to full Layer-3 IP packet tunneling (including dynamic address assignment and route advertisement capsules) over HTTP/3 on UDP port 443, powering Cloudflare WARP's default MASQUE tunnel mode since December 2024 ([MASQUE Protocol Overview](https://velivpn.com/protocols/masque/)).

## Initial Takeaways & Open Questions

- **VPN Disguised as HTTPS**: Running L3 tunnels inside TLS 1.3 + HTTP/3 on port 443 traverses firewalls that block WireGuard UDP ports while supporting FIPS-compliant TLS ciphers.
- **Next Deep-Research Questions**:
  1. Benchmark `CONNECT-IP` throughput and CPU overhead vs. kernel WireGuard on Linux/Android/macOS.
  2. Survey open-source `CONNECT-IP` server implementations suitable for self-hosted `Fleet` gateways.
