---
slug: blockstor-and-piraeus-linstor-drbd-for-kubernetes-and-talos-aug-2026
title: "Blockstor (Cozystack, Aug 2026) & Piraeus HA Controller: Kubernetes-Native CRD-Backed LINSTOR-Compatible DRBD Storage for Talos Linux"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-23"
next_refresh_at: "2027-03-23"
related_items:
  - blockstor-and-piraeus-ha-controller-on-talos-threadripper-cluster.md
  - talos-linux-v112-to-v114-immutable-k8s-os-2026-tpm-pcrs-image-cache-serve-and-atomic-ab-upgrades-2026.md
---

# `Blockstor` (`Cozystack`, Aug 2026) & `Piraeus HA Controller`: Kubernetes-Native CRD-Backed `LINSTOR`-Compatible `DRBD` Storage for `Talos Linux`

## Summary

Introduced by the `Cozystack` team in **August 2026**, **`Blockstor`** is a from-scratch Go reimplementation of the **`LINSTOR` control plane** backed natively by **Kubernetes CRDs and `controller-runtime` reconcilers**—speaking the exact `LINSTOR` REST API so existing **`linstor` CLI, `linstor-csi`, `piraeus-operator`, and `golinstor`** tooling works without modification while eliminating `LINSTOR`'s external database and polling state cache. Paired with **`Piraeus High Availability Controller`** (which monitors `DRBD` promotability per node to evict stuck pods on failed nodes), it offers a clean, Kubernetes-native `DRBD -> LUKS -> LVM/ZFS` storage stack explicitly E2E-tested on **`Talos Linux`**.

## Architecture & Evolution

- **Why `Blockstor` Replaced Polling `LINSTOR` Controller in `Cozystack` (Aug 4, 2026)**:
  - Traditional `LINSTOR` controllers are request-based and poll satellite nodes in real time while maintaining a separate DB; `Blockstor` stores all desired state in **Kubernetes CRDs**, yielding: (1) **no external DB to back up**, (2) **no in-memory controller state lost on restart**, and (3) **continuous reconciliation** rather than stale polling.
  - **`blockstor-satellite` DaemonSet**: Manages the node-local `DRBD -> LUKS -> STORAGE` (`LVM`, `LVM-thin`, `ZFS`, `ZFS-thin`, or file) stack via `drbdadm`, `lvs`, `zfs`, and `cryptsetup`, supporting TieBreaker/quorum policies, DRBD-free single-replica mode, online volume resize, and `zfs send/recv` / `thin-send-recv` snapshot shipping.
  - **Verification Rig**: Validated by `170,000` lines of Go tests + `46,000` lines of shell tests, `108` `envtest` integration tests against the real `linstor` Python client, **89 E2E scenarios on `Talos` + QEMU with real `DRBD`**, and a live upstream `LINSTOR` API parity harness.
- **`Piraeus High Availability Controller` (`piraeusdatastore/piraeus-ha-controller`)**:
  - Runs an agent on every node monitoring `DRBD` promotability. Once `DRBD` reports a replicated volume is promotable (proving no active writer remains on a dead node), the controller deletes stuck Pods attached to the dead node so Kubernetes reschedules them immediately (pods can opt out via `drbd.linbit.com/ignore-fail-over=""`).

## Design Trade-Offs & Failure Modes

- **Independent Project vs. LINBIT Commercial Support**: `Blockstor` is independent and **not** affiliated with or endorsed by LINBIT—for enterprise SLAs or `XCP-ng`/`XOSTOR` hypervisor pools, stick with upstream LINBIT `LINSTOR`; for Kubernetes-only `Talos` clusters, `Blockstor` removes the external-DB failure domain.
- **Quorum Discipline Still Applies**: Whether using upstream `LINSTOR` or `Blockstor`, 2-node clusters still require a diskless **TieBreaker** / 3rd quorum witness to prevent split-brain writes.

## Cross-Platform, Wasm & Android Implications

- Linux/Kubernetes bare-metal & VM storage plane (`Talos Linux` with `drbd` system extension + `LVM`/`ZFS`), providing replicated `ReadWriteOnce` block PVs for `PostgreSQL`/`CloudNativePG`, `OpenFGA`, `SpiceDB`, and `NATS JetStream`.

## Concrete Relevance to `developing-today/code`

- **Threadripper `Talos` Storage Architecture**: Evaluate **[`Blockstor` vs. upstream `Piraeus`/`LINSTOR` + `Piraeus HA Controller` on the 3-node `Talos` Threadripper cluster](blockstor-and-piraeus-ha-controller-on-talos-threadripper-cluster.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Blockstor`'s Aug 4, 2026 release, Go + `controller-runtime` CRD architecture, `LINSTOR` REST API compatibility (`linstor`, `linstor-csi`, `piraeus-operator`, `golinstor`), `DRBD -> LUKS -> LVM/ZFS` layering, TieBreaker/quorum & `zfs send/recv` snapshots, 89 `Talos`+QEMU `DRBD` E2E tests, non-affiliation with LINBIT, and `Piraeus HA Controller`'s promotability-based failover (`drbd.linbit.com/ignore-fail-over=""`) are verified directly from `cozystack.io` and `github.com/piraeusdatastore/piraeus-ha-controller`.

## Primary Citations

- [Cozystack Blog — `Blockstor`: A `LINSTOR`-Compatible CRD Storage System for Kubernetes & `Talos` (Aug 4, 2026)](https://cozystack.io/blog/2026/08/blockstor-linstor-compatible-storage-for-kubernetes/)
- [GitHub — `piraeusdatastore/piraeus-ha-controller` (`DRBD` Promotability Fast Pod Failover)](https://github.com/piraeusdatastore/piraeus-ha-controller)
