---
slug: iroh-1-0-self-hosted-relays-and-always-on-mesh-peer-for-id
title: "Designing Iroh 1.0 Self-Hosted Regional Relays & Always-On Mesh Peers for id"
category: decentralization-and-protocols
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md
---

# Designing `Iroh 1.0` Self-Hosted Regional Relays & Always-On Mesh Peers for `id`

## Starter Summary

Applies [`Iroh 1.0` (wire/API freeze, `QNT`, `iroh-blobs 0.90+`)](iroh-1-0-june-2026-wire-api-stability-qnt-nat-traversal-and-modular-protocols-2026.md) to `id`'s P2P sync topology, including always-on homelab/cloud store-and-forward peers and device-key rotation.

## Key Questions for `r2` Promotion

1. **Node-ID Custody & Revocation**: Define how `id` provisions, rotates, and revokes 32-byte `Iroh` Node IDs on lost devices.
2. **Relay & Always-On Peer Sizing**: Estimate memory/bandwidth for a self-hosted `iroh-relay` + always-on sync peer on homelab/Cloudflare/GCP.

## Primary Citations

- [n0 / Iroh — `iroh 1.0` Roadmap](https://www.iroh.computer/roadmap)
