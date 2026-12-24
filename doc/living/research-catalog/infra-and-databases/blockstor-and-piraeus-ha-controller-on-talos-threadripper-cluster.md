---
slug: blockstor-and-piraeus-ha-controller-on-talos-threadripper-cluster
title: "Evaluating Blockstor vs. Upstream Piraeus/LINSTOR + Piraeus HA Controller on a 3-Node Talos Threadripper Cluster"
category: infra-and-databases
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-23"
next_refresh_at: "2027-02-01"
related_items:
  - blockstor-and-piraeus-linstor-drbd-for-kubernetes-and-talos-aug-2026.md
---

# Evaluating `Blockstor` vs. Upstream `Piraeus`/`LINSTOR` + `Piraeus HA Controller` on a 3-Node `Talos` Threadripper Cluster

## Starter Summary

Evaluates [`Blockstor`'s CRD-backed `LINSTOR`-compatible controller and `Piraeus HA Controller`](blockstor-and-piraeus-linstor-drbd-for-kubernetes-and-talos-aug-2026.md) on a 3-node `Talos Linux` NVMe cluster.

## Key Questions for `r2` Promotion

1. **Failover Latency**: Measure `CloudNativePG` pod failover time under simulated node power-off with `Piraeus HA Controller`.
2. **LUKS + ZFS Overhead**: Measure `DRBD -> LUKS -> ZFS-thin` random 4K IOPS on NVMe RAID.

## Primary Citations

- [Cozystack Blog — `Blockstor`](https://cozystack.io/blog/2026/08/blockstor-linstor-compatible-storage-for-kubernetes/)
