---
slug: iroh-10-and-iroh-gossip-10-migration-for-id-and-fleet
title: "Planning Iroh 1.0 & Upcoming iroh-gossip 1.0 Wire-Break Migration for id & Fleet"
category: software-tools
lane: decentralization-and-protocols
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - iroh-10-frozen-wire-protocol-and-iroh-gossip-0102-road-to-10-2026.md
---

# Planning `Iroh 1.0` & Upcoming `iroh-gossip 1.0` Wire-Break Migration for `id` & `Fleet`

## Starter Summary

Plans upgrading `id` and `Fleet` onto [`Iroh 1.0` + `iroh-gossip 0.102.0` -> `1.0`](iroh-10-frozen-wire-protocol-and-iroh-gossip-0102-road-to-10-2026.md) while coordinating the upcoming `iroh-gossip 1.0` wire protocol break and always-on relay/peer deployment.

## Key Questions for `r2` Promotion

1. **Rolling Swarm Upgrade**: Upgrade all `id` nodes to `iroh-gossip 0.102.0` first before planning the `1.0` canary cutover.
2. **Key Backup & Revocation**: Define device Node ID backup/revocation policy before production rollout.

## Primary Citations

- [Iroh Blog — `iroh-gossip 0.102.0` & Road to `1.0` (Nov 3, 2026)](https://www.iroh.computer/blog/iroh-gossip-road-to-1-0)
