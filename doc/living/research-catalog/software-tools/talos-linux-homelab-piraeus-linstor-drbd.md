---
slug: talos-linux-homelab-piraeus-linstor-drbd
title: "Running Piraeus Operator (LINSTOR + DRBD) on Immutable Talos Linux System Extensions"
category: software-tools
lane: databases-authz-infra
status: r1
last_researched_at: "2026-12-21"
next_refresh_at: "2027-02-01"
related_items:
  - talos-linux-v112-immutable-k8s-uki-tpm-kubespan-2026.md
  - linbit-linstor-135-drbd-93-piraeus-operator-v211-k8s-2026.md
---

# Running `Piraeus Operator` (`LINSTOR` + `DRBD`) on Immutable `Talos Linux` System Extensions

## Starter Summary

Bridges [Talos Linux `v1.12`'s immutable UKI architecture](talos-linux-v112-immutable-k8s-uki-tpm-kubespan-2026.md) with [CNCF `Piraeus Operator v2.11` (`LINSTOR 1.35.3` / `DRBD 9.3.4`)](linbit-linstor-135-drbd-93-piraeus-operator-v211-k8s-2026.md) by replacing the runtime DRBD Module Loader with Sidero Image Factory system extensions.

## Key Questions for `r2` Promotion

1. **Extension & Kernel Sync**: Verify exact Image Factory schematic IDs (`drbd`, `zfs`, `iscsi-tools`) and Secure Boot UKI signing for Talos `v1.12`.
2. **Failover Latency**: Benchmark `drbd-reactor` pod failover timing on a 3-node Talos NVMe cluster.

## Primary Citations

- [GitHub — `piraeusdatastore/piraeus-operator` Releases](https://github.com/piraeusdatastore/piraeus-operator/releases)
