---
slug: headscale-custom-derp-vs-tailscale-peer-relays
title: "Self-Hosted Headscale + Custom DERP vs. Tailscale Peer Relays for Homelab & fleet"
category: protocols-standards
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - tailscale-peer-relays-ga-derp-nat-traversal-2026.md
---

# Self-Hosted `Headscale` + Custom DERP vs. Tailscale Peer Relays for Homelab & `fleet`

## Starter Summary

Weighs running a fully sovereign **`Headscale` + custom DERP** stack on NixOS against using Tailscale's free Personal plan with **[Tailscale Peer Relays GA](tailscale-peer-relays-ga-derp-nat-traversal-2026.md)** for our homelab Threadripper cluster and `fleet` nodes.

## Key Questions for `r2` Promotion

1. **Operational Overhead vs. Sovereignty**: Document `Headscale` OIDC/ACL maintenance burden vs. Tailscale control-plane convenience.
2. **Peer Relay Support in Headscale**: Track whether Headscale supports Tailscale's Peer Relay protocol or requires standalone DERP servers.

## Primary Citations

- [Tailscale Blog — Peer Relays GA (Feb 18, 2026)](https://tailscale.com/blog/peer-relays-ga)
