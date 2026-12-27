---
slug: masque-connect-udp-ip-homelab-tunnels
title: "MASQUE (CONNECT-UDP / CONNECT-IP) + Multipath QUIC for NAT-Traversing Homelab Tunnels"
category: protocols-standards
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - http3-webtransport-masque-multipath-quic-2026.md
---

# MASQUE (`CONNECT-UDP` / `CONNECT-IP`) + Multipath QUIC for NAT-Traversing Homelab Tunnels

## Starter Summary

[MASQUE over HTTP/3](http3-webtransport-masque-multipath-quic-2026.md) tunnels UDP, IP, and Ethernet packets inside standard HTTP/3 traffic, enabling WireGuard-like or VPN-like connectivity through strict firewalls and seamless Wi-Fi/cellular handoff when paired with Multipath QUIC + EPS scheduling.

## Key Questions for `r2` Promotion

1. **MASQUE vs. Tailscale/Iroh Relays**: Compare latency, MTU fragmentation overhead, and Cloudflare/self-hosted proxy ergonomics for homelab `fleet` access.
2. **Capsule Loss Recovery**: Evaluate when HTTP/3 capsule-level FEC or stream reliability helps vs. hurts inner TCP/QUIC congestion control.

## Primary Citations

- [TUM / ANRW 2026 — Cooperative Multipath MASQUE Scheduling (PDF)](https://www.net.in.tum.de/fileadmin/bibtex/publications/papers/petri-anrw2026-u-and-i.pdf)
