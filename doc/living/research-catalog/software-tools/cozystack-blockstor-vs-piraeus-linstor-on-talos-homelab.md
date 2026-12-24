---
slug: cozystack-blockstor-vs-piraeus-linstor-on-talos-homelab
title: "Evaluating Cozystack Blockstor vs. Piraeus/LINSTOR + DRBD 9.3 on Talos Linux Homelab"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - cozystack-blockstor-linstor-compatible-drbd-on-talos-linux-2026.md
---

# Evaluating `Cozystack` `Blockstor` vs. `Piraeus`/`LINSTOR` + `DRBD 9.3` on `Talos Linux` Homelab

## Starter Summary

Compares [`Cozystack` `Blockstor` (CRD-native LINSTOR-compatible)](cozystack-blockstor-linstor-compatible-drbd-on-talos-linux-2026.md) against upstream `Piraeus Operator` + `linstor-server` on `Talos Linux` (`siderolabs/drbd 9.3.3`) for Drew's Threadripper homelab.

## Key Questions for `r2` Promotion

1. **Failover & Quorum**: Verify 2-node + TieBreaker vs. 3-node quorum behavior during power-loss testing.
2. **Upgrade Safety**: Automate Talos schematic + `siderolabs/drbd` version pinning.

## Primary Citations

- [Cozystack Blog — `Blockstor` (Aug 4, 2026)](https://cozystack.io/blog/2026/08/blockstor-linstor-compatible-storage-for-kubernetes/)
