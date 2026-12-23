---
slug: iroh-10-upgrade-audit-before-035-relay-sunset-for-id
title: "Auditing id & developing-today/code for Iroh 1.0 Upgrade Before the Dec 31, 2026 0.35x Relay Sunset"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-01-15"
related_items:
  - iroh-10-dial-keys-not-ips-websocket-relays-and-iroh-gossip-0102-2026.md
---

# Auditing `id` & `developing-today/code` for `Iroh 1.0` Upgrade Before the Dec 31, 2026 `0.35x` Relay Sunset

## Starter Summary

Urgent audit prompted by [`Iroh 1.0`'s Dec 31, 2026 `v0.35x` public relay sunset](iroh-10-dial-keys-not-ips-websocket-relays-and-iroh-gossip-0102-2026.md) to verify all `iroh`, `iroh-blobs`, and `iroh-gossip` versions in `developing-today/code` and plan self-hosted `iroh-relay` coverage.

## Key Questions for `r2` Promotion

1. **Dependency Pin Check**: Confirm whether any workspace crate still depends on `iroh 0.35.x` or `0.9x`.
2. **Self-Hosted Relay**: Evaluate running `iroh-relay` on homelab/Cloudflare to avoid public relay rate limits.

## Primary Citations

- [Iroh Blog — `Iroh 1.0` & Relay Sunset Schedule (Jun 15, 2026)](https://www.iroh.computer/blog/v1)
