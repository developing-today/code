---
slug: talos-linstor-blockstor-homelab-k8s-storage
title: "Evaluating Cozystack Blockstor vs. Upstream LINSTOR/Piraeus on Homelab Talos Linux"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-22"
next_refresh_at: "2027-02-01"
related_items:
  - talos-linux-drbd-linstor-blockstor-cozystack-2026.md
---

# Evaluating `Cozystack` `Blockstor` vs. Upstream `LINSTOR`/`Piraeus` on Homelab `Talos Linux`

## Starter Summary

Follows up on [Talos `1.13` + `DRBD 9.3.1` + `Blockstor` research](talos-linux-drbd-linstor-blockstor-cozystack-2026.md) to establish a safe, reproducible 3-node homelab storage blueprint avoiding the `DRBD 9.3.1` `kTLS` bad-page trap.

## Key Questions for `r2` Promotion

1. **DRBD `9.3.1` `kTLS` Fix Status**: Verify upstream `LINBIT/drbd#134` patch version before enabling `tls yes` on Linux `6.18+` / Talos `1.13+`.
2. **`Blockstor` Production Readiness**: Track split-brain recovery and satellite attachment maturity vs. upstream LINSTOR.

## Primary Citations

- [Cozystack Blog — `Blockstor` (Aug 4, 2026)](https://cozystack.io/blog/2026/08/blockstor-linstor-compatible-storage-for-kubernetes/)
