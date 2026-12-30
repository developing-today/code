---
slug: xostor-vs-ceph-vs-linstor-homelab-clusters
title: "Hyperconverged Storage Showdown: XOSTOR (LINSTOR/DRBD) vs. Ceph vs. ZFS Replication on 3-Node Clusters"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - linbit-linstor-135-drbd-93-piraeus-operator-v211-k8s-2026.md
  - xcp-ng-83-lts-xostor-xen-orchestra-6-xo-lite-2026.md
---

# Hyperconverged Storage Showdown: `XOSTOR` (`LINSTOR`/`DRBD`) vs. Ceph vs. ZFS Replication on 3-Node Clusters

## Starter Summary

Compares [LINSTOR/DRBD (`Piraeus`)](linbit-linstor-135-drbd-93-piraeus-operator-v211-k8s-2026.md) and [XCP-ng `8.3 LTS` `XOSTOR`](xcp-ng-83-lts-xostor-xen-orchestra-6-xo-lite-2026.md) against Rook/Ceph and async ZFS `sanoid`/`syncoid` replication for 3-node homelab clusters.

## Key Questions for `r2` Promotion

1. **4K Random Sync Write Latency**: Compare DRBD Protocol C synchronous NVMe latency on 10GbE/25GbE vs. Ceph 3x replication.
2. **Split-Brain & Quorum Recovery**: Document exact quorum tie-breaker rules (2 data replicas + 1 diskless tie-breaker) on 3-node homelabs.

## Primary Citations

- [XCP-ng Docs — `XOSTOR` Status on `8.3 LTS`](https://docs.xcp-ng.org/releases/release-8-3/)
