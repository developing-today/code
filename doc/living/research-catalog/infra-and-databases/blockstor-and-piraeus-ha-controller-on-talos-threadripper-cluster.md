---
slug: blockstor-and-piraeus-ha-controller-on-talos-threadripper-cluster
title: "Evaluating Blockstor vs. Upstream Piraeus/LINSTOR + Piraeus HA Controller on a 3-Node Talos Threadripper Cluster"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-25"
next_refresh_at: "2027-03-25"
related_items:
  - blockstor-and-piraeus-linstor-drbd-for-kubernetes-and-talos-aug-2026.md
  - drbd-935-linstor-tiebreaker-quorum-and-nvme-of-for-talos-homelab.md
  - talos-linux-v112-to-v114-immutable-k8s-os-2026-tpm-pcrs-image-cache-serve-and-atomic-ab-upgrades-2026.md
  - xcpng-83-lts-xostor-linstor-drbd-vs-talos-baremetal-for-homelab.md
---

# Evaluating `Blockstor` vs. Upstream `Piraeus`/`LINSTOR` + `Piraeus HA Controller` on a 3-Node `Talos` Threadripper Cluster

## Summary

On a **3-node `Talos Linux` Threadripper NVMe cluster**, choosing between **`Blockstor`** (Cozystack's August 2026 Go/CRD reimplementation of the `LINSTOR` control plane) and **upstream `Piraeus Operator v2` / `LINSTOR`** is a trade-off between **control-plane simplicity** and **battle-tested DRBD/failover maturity**. `Blockstor` removes `LINSTOR`'s external database and real-time node-polling model by storing all desired/observed state in Kubernetes CRDs via Server-Side Apply while keeping wire compatibility with `linstor-csi` and `linstor` CLI—and is E2E-tested on `Talos` (`89` QEMU+DRBD scenarios). However, `Blockstor`'s authors explicitly warn that **`piraeus-ha-controller` pairing is not yet covered by automated tests** and that the DRBD kernel/split-brain satellite layer remains its primary risk. Furthermore, a November 2026 production bug in `piraeus-ha-controller v1.3.2` (`#158`) revealed that its default `5s` failover timeout can force-demote a healthy DRBD Primary after a brief network flap due to a stale 5-second status snapshot. For production stateful workloads (`CloudNativePG`, `OpenFGA`, `NATS JetStream`) on a 3-node Threadripper cluster today, **upstream `Piraeus Operator v2` + `LINSTOR` + `piraeus-ha-controller` (with `--fail-over-timeout=30s`–`60s`)** is the safer default, while **`Blockstor`** is an ideal candidate for a dedicated staging/canary evaluation pool.

## Architecture & Evolution

- **Upstream `Piraeus Operator v2` + `LINSTOR` (`piraeus.io`)**:
  - Runs the Java-based `linstor-controller` (backed by Kubernetes CRDs in Piraeus v2 or external DB) plus `linstor-satellite` DaemonSets, `linstor-csi` controller/node plugins, and `piraeus-ha-controller`.
  - Mature DRBD 9.x lifecycle management, official Helm/operator support, and decades of LINBIT DRBD operational hardening.
- **`Blockstor` (`cozystack/blockstor`, Aug–Nov 2026)**:
  - Splits cleanly into three Go components published to GHCR: `blockstor-controller` (`controller-runtime` reconcilers), `blockstor-apiserver` (stateless mTLS `LINSTOR`-compatible REST front end on port `3371`), and `blockstor-satellite` (per-node DaemonSet watching its own `Spec.NodeName` slice and writing `Status` via Server-Side Apply field managers).
  - Eliminates central controller→node polling and in-memory state loss on controller restart. Supports `DRBD -> LUKS -> STORAGE` (`LVM`, `LVM-thin`, `ZFS`, `ZFS-thin`, file), automatic **TieBreaker** placement on a 3rd node when `placementCount: "2"`, `zfs send/recv` snapshot shipping, and an in-place LINSTOR migration tool (`blockstor.org/docs/quickstart/`).
- **Talos Linux Host Prerequisites**:
  - Both stacks require a **Talos Image Factory** image containing the **`drbd`** and **`zfs`** (or `lvm`) system extensions plus CPU microcode/firmware (`cozystack.io/docs/install/talos/image-factory/`, Dec 2026), running Kubernetes `>= 1.33` and upgrading strictly across adjacent Talos minors.

## Mechanics, Protocols & State Models

| Dimension                   | Upstream `Piraeus v2` / `LINSTOR`                    | `Blockstor` (`cozystack/blockstor`)                                       | 3-Node Threadripper Implication                                           |
| :-------------------------- | :--------------------------------------------------- | :------------------------------------------------------------------------ | :------------------------------------------------------------------------ |
| Control-plane state         | `linstor-controller` (request/poll + k8s CRD DB)     | Pure Go `controller-runtime` CRDs + Status SSA                            | `Blockstor` avoids stale polling and Java memory overhead                 |
| CSI & CLI compatibility     | Native `linstor-csi` + `linstor` CLI                 | Same `linstor-csi` (`linstor.csi.linbit.com`) + `blockstor`/`linstor` CLI | Drop-in `StorageClass` compatibility (`WaitForFirstConsumer`)             |
| 3-node quorum layout        | `placementCount: "2"` + diskless TieBreaker (or `3`) | `placementCount: "2"` auto-adds TieBreaker on 3rd node                    | Prevents split-brain on 3-node cluster without paying 3x NVMe capacity    |
| `piraeus-ha-controller`     | Bundled & tested with Piraeus Datastore              | Claimed compatible; **explicitly untested** in CI (Aug 2026 blog)         | Must validate failover explicitly before trusting `Blockstor` for prod HA |
| Storage layering            | `DRBD -> LUKS -> ZFS-thin / LVM-thin`                | `DRBD -> LUKS -> ZFS-thin / LVM-thin / file`                              | Identical kernel data path (`drbdadm`, `cryptsetup`, `zfs`)               |
| Commercial / community risk | LINBIT-backed ecosystem; mature DRBD edge cases      | Independent, young, mostly single-author; no Helm chart yet               | Run `Piraeus v2` for prod DBs; track `Blockstor` in staging               |

### `Piraeus HA Controller` Failover State Machine

1. **Without HA Controller**: When a Talos node loses power, Kubernetes waits up to `~15 minutes` before force-detaching the `VolumeAttachment` and rescheduling a `ReadWriteOnce` pod (`github.com/piraeusdatastore/piraeus-ha-controller`).
2. **With HA Controller**: Every node runs an agent monitoring local DRBD promotability. When the surviving replicas confirm the volume is promotable (proving the dead node cannot write because DRBD `auto-quorum: suspend-io` and `on-suspended-primary-outdated: force-secondary` fenced it), the controller taints the failed node, evicts the stuck pod, and force-detaches its `VolumeAttachment`.
3. **Opt-Out Annotation**: Workloads that manage their own application-level replication (such as multi-instance `CloudNativePG` clusters where you prefer PG streaming failover over storage-level pod eviction) can exempt specific pods via `drbd.linbit.com/ignore-fail-over=""`.

## Benchmarks, Performance & Operational Constraints

- **Observed `CloudNativePG` Failover Latency**: In an October 20, 2026 Hetzner Kubernetes benchmark of `CloudNativePG` + `Piraeus HA Controller` under hard node power-off, the HA controller detected the dead DRBD resource and initiated failover at **`+35.6 s`**—dramatically faster than Kubernetes' default `~15 min` stuck-volume timeout (`mitjamartini.com`).
- **Expected `DRBD -> LUKS -> ZFS-thin` Overhead on NVMe**:
  - **DRBD Synchronous Replication (Protocol C)**: Adds one network RTT per synchronous write (`~0.1–0.3 ms` over `10–25 GbE`, cutting single-queue `qd=1` 4K random write IOPS far more than high-queue-depth workloads).
  - **LUKS (`dm-crypt`)**: Threadripper AES-NI / VAES hardware acceleration keeps bulk encryption overhead modest, though `dm-crypt` workqueue serialization can add latency on ultra-fast Gen4/Gen5 NVMe unless `--perf-no_read_workqueue` / `--perf-no_write_workqueue` flags are tuned.
  - **ZFS-thin (`zvol`) vs. LVM-thin**: `ZFS-thin` provides end-to-end checksums and `zfs send/recv` snapshot shipping at the cost of higher write amplification and ARC RAM consumption compared to raw `LVM-thin` (`lvs`); align `volblocksize` (`8K` for PostgreSQL) to avoid read-modify-write penalties.

## Design Trade-Offs & Failure Modes

- **Critical Hazard — `piraeus-ha-controller#158` Stale-Snapshot Force Demotion (Nov 13, 2026)**:
  - On `piraeus-ha-controller v1.3.2` + `DRBD 9.3.4` with default `--fail-over-timeout=5s`, a transient storage-switch reset caused a peer agent to trigger eviction while the Primary's agent relied on a 5-second-old DRBD status snapshot—executing `drbdsetup secondary --force` **`~3.7 s` after DRBD had already resumed healthy I/O**. The kernel rejected writes, aborted the filesystem journal, and remounted the volume read-only (`github.com/piraeusdatastore/piraeus-ha-controller/issues/158`).
  - **Mandatory Mitigation**: Never run default `5s` failover timeout on a homelab switch; set `--fail-over-timeout=30s` to `60s` on `LinstorCluster` (and prefer `CloudNativePG` native streaming replicas on local/separate PVs where sub-10s failover is needed without storage-layer fencing flaps).
- **`Blockstor` Early-Stage Risks**: Cozystack's August 2026 announcement candidly notes `Blockstor` was written mostly by one author, lacks a Helm chart, has not been tested outside Talos, and has **untested `ha-controller` pairing** and **DRBD split-brain/attachment edge cases** as its top remaining risks.
- **Double-Replication Trap with `CloudNativePG`**: Running 3-instance `CloudNativePG` _on top of_ 2-replica DRBD yields 6x write amplification. Either run 1–2 `CloudNativePG` instances on 2-replica+TieBreaker DRBD (for fast pod-move durability) OR 3-instance `CloudNativePG` on DRBD-free single-replica local ZFS/LVM PVs (`drbd.linbit.com/ignore-fail-over=""`).

## Cross-Platform, Wasm & Android Implications

- Strictly a Linux kernel (`DRBD 9.x`, `dm-crypt`, `ZFS`/`LVM`) and Kubernetes bare-metal/VM storage plane (`Talos Linux` on x86_64 Threadripper or ARM64 servers), providing durable `ReadWriteOnce` block PVs beneath API and sync services consumed by desktop, Wasm, and Android clients.

## Concrete Relevance to `developing-today/code`

- **`Fleet` & Homelab Threadripper Cluster**: Deploy **upstream `Piraeus Operator v2` + `LINSTOR`** on Talos Image Factory nodes (`drbd` + `zfs` extensions) with `--fail-over-timeout=60s` for production stateful services (`PostgreSQL`/`CloudNativePG`, `OpenFGA`/`SpiceDB`, `NATS JetStream`), and evaluate **`Blockstor`** in a non-critical staging pool to track its CRD-native reconciliation and `ha-controller` test coverage.
- **`id` & `Launchpad`**: Avoid double-replication overhead on `id` metadata databases and `Launchpad` control-plane stores by choosing either DRBD `placementCount: "2"` + TieBreaker for single-writer services (`NATS`/SQLite/single-PG) or DRBD-free local NVMe PVs for multi-replica Raft/CNPG clusters.
- **`Super` & `ROC Arcade`**: Store immutable build caches and large media/asset repositories on dedicated ZFS/R2-backed tiers rather than paying synchronous DRBD Protocol C latency for rebuildable caches.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Blockstor`'s Go/`controller-runtime` CRD + SSA architecture, `LINSTOR` REST API parity (`port 3371` mTLS), 89 Talos+QEMU E2E tests, non-affiliation with LINBIT, lack of Helm chart, and untested `ha-controller` pairing are verified from `cozystack.io` and `blockstor.org`. `Piraeus HA Controller`'s promotability-based failover, `~15 min` Kubernetes baseline, `drbd.linbit.com/ignore-fail-over=""` annotation, and the `v1.3.2` stale-snapshot force-demotion bug (`#158`, `~3.7 s` post-recovery demotion) are verified from `github.com/piraeusdatastore/piraeus-ha-controller`. The `+35.6 s` CNPG power-off failover timing is verified from `mitjamartini.com` (Oct 20, 2026). Talos Image Factory `drbd` + `zfs` extension requirements and Kubernetes `>= 1.33` floor are verified from `cozystack.io/docs/install/talos/image-factory/`.
- **Vendor Claims**: `Blockstor`'s claim that `ha-controller` works unchanged via LINSTOR API parity is explicitly flagged by the authors themselves as unverified by automated tests.
- **Speculation / Benchmark Plan**: Exact 4K random IOPS deltas for `DRBD -> LUKS -> ZFS-thin` vs. `LVM-thin` on the 3-node Threadripper NVMe RAID have not yet been measured in-cluster and must be benchmarked with `fio` (`qd=1` and `qd=32`, `bs=4k`/`8k`, `direct=1`, `sync=1`) over the actual cluster interconnect.

## Primary Citations

- [Cozystack Blog — `Blockstor`: A `LINSTOR`-Compatible Storage System for Kubernetes (Aug 4, 2026)](https://cozystack.io/blog/2026/08/blockstor-linstor-compatible-storage-for-kubernetes/)
- [Blockstor Docs — Quickstart (`v` Releases, mTLS Port `3371`, ZFS Pools & TieBreaker, Nov 27, 2026)](https://blockstor.org/docs/quickstart/)
- [GitHub — `cozystack/blockstor`](https://github.com/cozystack/blockstor)
- [GitHub — `piraeusdatastore/piraeus-ha-controller` (Promotability Failover & Annotations)](https://github.com/piraeusdatastore/piraeus-ha-controller)
- [GitHub — `piraeusdatastore/piraeus-ha-controller#158`: Suspended-Pod Force Demotion on Stale 5s DRBD Snapshot (Nov 13, 2026)](https://github.com/piraeusdatastore/piraeus-ha-controller/issues/158)
- [Mitja Martini — Postgres with CloudNativePG on Hetzner & Piraeus HA Controller Failover (`+35.6 s`, Oct 20, 2026)](https://mitjamartini.com/en/posts/2026/10/postgres-sync-replication-local-disks-hetzner/)
- [Cozystack Docs — Talos Linux Image Factory (`drbd` + `zfs` Extensions, Dec 18, 2026)](https://cozystack.io/docs/install/talos/image-factory/)

## Related Research Catalog Entries

- [`Blockstor` (Cozystack, Aug 2026) & `Piraeus HA Controller`](blockstor-and-piraeus-linstor-drbd-for-kubernetes-and-talos-aug-2026.md)
- [`DRBD 9.3.5`, `LINSTOR` TieBreaker Quorum & NVMe-oF for `Talos` Homelab](drbd-935-linstor-tiebreaker-quorum-and-nvme-of-for-talos-homelab.md)
- [`Talos Linux` `v1.12`–`v1.14` Immutable K8s OS (2026)](talos-linux-v112-to-v114-immutable-k8s-os-2026-tpm-pcrs-image-cache-serve-and-atomic-ab-upgrades-2026.md)
- [`XCP-ng 8.3 LTS` `XOSTOR` (`LINSTOR`/`DRBD`) vs. `Talos` Bare-Metal for Homelab](xcpng-83-lts-xostor-linstor-drbd-vs-talos-baremetal-for-homelab.md)
