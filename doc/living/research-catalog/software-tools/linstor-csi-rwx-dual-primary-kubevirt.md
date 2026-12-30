# LINSTOR CSI `ReadWriteMany` Block Volumes & DRBD 9 Dual-Primary for KubeVirt

- **Slug**: `linstor-csi-rwx-dual-primary-kubevirt`
- **Category**: `software-tools`
- **Lane**: `lane-4` (`databases-authz-infra`)
- **Status**: `deep-research-complete` (`r2`)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [KubeVirt VM Live Migration on Talos Linux + LINSTOR/DRBD 9](./kubevirt-live-migration-talos-linstor-drbd.md)
  - [LINBIT LINSTOR 1.35, DRBD 9.3 & Piraeus Operator v2.11+ on Kubernetes](./linbit-linstor-135-drbd-93-piraeus-operator-v211-k8s-2026.md)
  - [Cozystack Blockstor vs. Piraeus LINSTOR on Talos Homelab](./cozystack-blockstor-vs-piraeus-linstor-on-talos-homelab.md)
  - [Designing a 3-Node DRBD 9.3.5 + LINSTOR Tiebreaker Quorum & NVMe/TCP Layout for Talos Homelab Nodes](../infra-and-databases/drbd-935-linstor-tiebreaker-quorum-and-nvme-of-for-talos-homelab.md)

## 1. Executive Summary

Across **Piraeus Operator `v2.10.0` → `v2.12.1`** (Nov 2025 – Oct 2026, shipping `LINSTOR 1.35.3` and `LINSTOR CSI 1.13.2`), **LINSTOR CSI** supports two sharply separated `ReadWriteMany` (`RWX`) implementations in Kubernetes:

1. **Filesystem-mode `RWX` (`volumeMode: Filesystem`)**: Backed by the `linstor-csi-nfs-server` DaemonSet, which runs **NFS-Ganesha** exports coordinated by **`DRBD Reactor`** on any node holding a replica (`hostNetwork: true` on `linstor-csi-node` for stable mount IPs, and `fsGroupPolicy: File` added in `v2.12.0`). Incompatible with LINSTOR Consistency Groups.
2. **Block-mode `RWX` (`volumeMode: Block`)**: Backed directly by **DRBD 9 temporary dual-primary** (`allow-two-primaries`), strictly gated by the CSI driver to **KubeVirt live migration** pods carrying the `vm.kubevirt.io/name` label (rejecting non-KubeVirt pods with `FailedPrecondition`). Fully compatible with **Consistency Groups** (`linstor.csi.linbit.com/consistency-group`) and **`VolumeGroupSnapshot`** (added in `v2.11.0`, Aug 2026) so multi-disk VMs migrate and snapshot atomically.

## 2. Architecture, History & StorageClass Mechanics

### Evolution Across Piraeus Operator `v2.10`–`v2.12`

Per the official [Piraeus Datastore Changelog (`v2.12.1`)](https://piraeus.io/docs/v2.12.1/CHANGELOG/) and [Components Reference](https://piraeus.io/docs/v2.12.1/explanation/components/):

- **`v2.10.0` (Nov 5, 2025)**: Added native Filesystem `RWX` via `linstor-csi-nfs-server` + `DRBD Reactor`, `VolumeGroupSnapshot` support, `LINSTOR Affinity Controller` integration, and switched LINSTOR CSI to `hostNetwork: true` so NFS mounts use stable node IPs.
- **`v2.10.5`–`v2.10.6` (Mar–May 2026)**: Fixed NFS-Ganesha monitoring template compatibility and NFS server DaemonSet capabilities.
- **`v2.11.0` (Aug 4, 2026)**: Enabled **Consistency Groups** in `LINSTOR CSI 1.12.0` (`linstor.csi.linbit.com/consistency-group` PVC label) and added `LinstorCluster.spec.maxConcurrentEvacuations`.
- **`v2.12.0`–`v2.12.1` (Sep–Oct 2026)**: Raised minimum Kubernetes to `v1.30`, set `fsGroupPolicy: File` on the `CSIDriver` (so `fsGroup` ownership now applies to Filesystem `RWX` exports as well as `RWO`), updated to `LINSTOR 1.35.3` / `LINSTOR CSI 1.13.2`, granted CSI Controller `patch` permission on the NFS reactor `ConfigMap`, and added automatic `drbd-reactor` container restarts when metrics stall.

### `StorageClass` Parameters for KubeVirt Live Migration on Talos Linux

For KubeVirt VMs on Talos Linux + Piraeus Operator `v2.12.1`, configure a dedicated **Block `RWX`** `StorageClass` rather than sharing a Filesystem `RWX` class:

```yaml
apiVersion: storage.k8s.io/v1
kind: StorageClass
metadata:
  name: linstor-kubevirt-rwx-block
provisioner: linstor.csi.linbit.com
allowVolumeExpansion: true
volumeBindingMode: WaitForFirstConsumer
reclaimPolicy: Delete
parameters:
  linstor.csi.linbit.com/storagePool: lvm-thin-nvme
  linstor.csi.linbit.com/autoPlace: "2"
  linstor.csi.linbit.com/allowRemoteVolumeAccess: "true"
  property.linstor.csi.linbit.com/DrbdOptions/Net/protocol: "C"
  property.linstor.csi.linbit.com/DrbdOptions/auto-quorum: "suspend-io"
  property.linstor.csi.linbit.com/DrbdOptions/Resource/on-no-data-accessible: "suspend-io"
  property.linstor.csi.linbit.com/DrbdOptions/Resource/on-suspended-primary-outdated: "force-secondary"
```

- **Why `allowRemoteVolumeAccess: "true"` matters**: During KubeVirt live migration on a 3-node cluster with `autoPlace: "2"`, the destination `virt-launcher` pod may land on the 3rd (tiebreaker) node that has no local diskful replica. `allowRemoteVolumeAccess: "true"` allows LINSTOR CSI to attach a diskless client on the target node instead of blocking scheduling with strict `PV.spec.nodeAffinity`. If you set `allowRemoteVolumeAccess: "false"` for strict data locality, `linstor-affinity-controller` must be deployed (and live migration is restricted to nodes holding diskful replicas).
- **Dynamic vs. Static `allow-two-primaries`**: Do **not** statically leave `DrbdOptions/Net/allow-two-primaries: "yes"` enabled on general-purpose volumes. In modern `LINSTOR CSI` (`v1.12+` / Piraeus `v2.11+`), the CSI driver temporarily enables dual-primary only during the KubeVirt live-migration attachment window for `volumeMode: Block` PVCs carrying `vm.kubevirt.io/name`, and tears it down once the source `virt-launcher` detaches ([Piraeus Consistency Groups Docs](https://piraeus.io/docs/v2.11.0/how-to/consistency-groups/)).
- **Multi-Disk VM Consistency Groups**: Attach `metadata.labels["linstor.csi.linbit.com/consistency-group"]: "<vm-name>"` to all `DataVolume`/PVC disks of a multi-disk VM (CDI propagates `DataVolume` labels onto created PVCs). All member disks share one `cg-<uuid>` LINSTOR resource, one DRBD replication connection, and atomic `VolumeGroupSnapshot` crash-consistency (`external-snapshotter >= v8.6.0` with `--feature-gates=CSIVolumeGroupSnapshot=true`).

## 3. Block `RWX` vs. Filesystem `RWX` Comparison

| Dimension                | Block `RWX` (`DRBD 9` Dual-Primary)                                                                  | Filesystem `RWX` (`linstor-csi-nfs-server` + `DRBD Reactor`)                                        |
| ------------------------ | ---------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------- |
| **PVC `volumeMode`**     | `Block`                                                                                              | `Filesystem`                                                                                        |
| **Access Guard**         | Strictly gated to KubeVirt (`vm.kubevirt.io/name`); non-KubeVirt pods fail with `FailedPrecondition` | Any multi-pod workload (`Deployment`, `StatefulSet`, shared scratch)                                |
| **Data Path**            | Direct kernel DRBD block device (`/dev/drbd*`)                                                       | NFS-Ganesha export over `DRBD Reactor` HA failover                                                  |
| **Consistency Groups**   | **Supported** (atomic multi-disk live migration & `VolumeGroupSnapshot`)                             | **Unsupported** (NFS export incompatible with consistency groups)                                   |
| **`fsGroup` Handling**   | N/A (raw block device owned by QEMU)                                                                 | `fsGroupPolicy: File` (`v2.12.0+` recursively chowns export on mount)                               |
| **Primary Failure Mode** | Conflicting writes during dual-primary window if QEMU fencing fails or DRBD network splits           | Brief NFSv4 grace-period pause during `DRBD Reactor` primary failover; large `fsGroup` chown stalls |

## 4. Failure Modes, Performance & Network Sizing

1. **Conflicting Writes During Dual-Primary Window (`LINBIT/drbd#161`)**: Upstream `LINBIT/drbd#161` documents a `DRBD 9.3.4` failure mode where a conflicting write inside the `allow-two-primaries` window of a live migration triggers `"FATAL: Local commit of prepared ... failed!"`, minting two divergent current UUIDs and leaving a `SyncTarget` stuck `Inconsistent`/`StandAlone`. _Mitigation_: ensure KubeVirt/QEMU never writes from source and target concurrently, keep a 3-node (2+1 tiebreaker) quorum so minority partitions suspend I/O immediately, and test live-migration abort drills before upgrading Talos DRBD extensions.
2. **10 GbE vs. 25 GbE Convergence Math (Analytical Bound, Not Vendor Benchmark)**:
   - Under `Protocol C`, every guest write traverses the replication link synchronously while QEMU simultaneously copies dirty guest RAM pages over the migration network.
   - On a **shared 10 GbE** link (~1.15 GB/s usable), a VM dirtying RAM at 400 MB/s while writing 300 MB/s to disk leaves ~450 MB/s for baseline RAM transfer—a 32 GiB VM takes **~70–90+ seconds** to converge and risks auto-converge throttling if a second VM migrates concurrently.
   - On **dedicated 25 GbE** (~2.8 GB/s usable) or separated 10 GbE storage + 10 GbE migration VLANs, storage I/O and RAM copy no longer contend, keeping p99 block write latency bounded and enabling predictable multi-VM node drains.
3. **`fsGroupPolicy: File` Latency Trap on Filesystem `RWX`**: Upgrading to Piraeus `v2.12.0+` applies `fsGroup` ownership changes across all files on an NFS `RWX` export when a pod starts. On directories with millions of small files, set `fsGroupChangePolicy: OnRootMismatch` in the pod `securityContext`.
4. **Talos Linux Read-Only Host Prerequisites**: Remember to apply the [Talos `LinstorSatelliteConfiguration`](https://piraeus.io/docs/v2.12.1/how-to/talos/) (`/var/etc/lvm/*`, `usermode_helper=disabled`, `drbd_transport_tcp`, `dm-thin-pool`) so satellites and CSI nodes stay healthy across immutable Talos upgrades.

## 5. Cross-Platform, Wasm & Android Implications

- Runs strictly on Linux KVM hypervisor nodes (`x86_64`/`aarch64`). For `id` Wasm and Android (`Launchpad`) build/test pipelines, KubeVirt VMs on `linstor-kubevirt-rwx-block` can host isolated Android emulators, Windows/Linux cross-compilers, or untrusted tenant runners that survive bare-metal Talos node maintenance without interrupting active builds.

## 6. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Fleet` (Bare-Metal PaaS & Homelab)**: Pair `linstor-kubevirt-rwx-block` (with `linstor.csi.linbit.com/consistency-group` labels propagated by CDI) with Kube-OVN IP/MAC preservation to enable zero-downtime Talos OS upgrades for KubeVirt VMs hosting untrusted tenant workloads or stateful build VMs.
- **`Super` & `id`**: Keep `Super` databases and `id` hosted-sync services on `ReadWriteOnce` (`RWO`) volumes (never dual-primary Block `RWX`) and reserve Filesystem `RWX` strictly for stateless shared artifacts—never for SQLite or RocksDB/redb files.
- **`Launchpad` & `Roc`**: Use ephemeral KubeVirt VMs backed by Consistency Group snapshots of a golden Nix/Roc/Android-SDK image to spin up reproducible CI/test runners on the Threadripper cluster with fast rollback.

## 7. Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Piraeus Operator `v2.10.0`–`v2.12.1` component architecture (`linstor-csi-nfs-server`, `ha-controller`, `linstor-affinity-controller`, `hostNetwork: true`, `fsGroupPolicy: File`, `LINSTOR 1.35.3`, `LINSTOR CSI 1.13.2`), Consistency Group `Block RWX` support vs. `Filesystem RWX` incompatibility, `external-snapshotter >= v8.6.0` + `CSIVolumeGroupSnapshot=true` requirement, `allowRemoteVolumeAccess` affinity semantics, and `LINBIT/drbd#161` dual-primary live-migration conflict issue are verified directly from `piraeus.io` and `github.com/LINBIT/drbd/issues`.
- **Vendor Claims**: Red Hat OpenShift Virtualization certification (`vmLiveMigration`, `storageProfilesWithRWX`) and `vm.kubevirt.io/name` `FailedPrecondition` enforcement are LINBIT-published certification claims (cross-referenced from our companion `kubevirt-live-migration-talos-linstor-drbd.md` review).
- **Speculation**: The 10 GbE vs. 25 GbE live-migration convergence estimates above are first-principles bandwidth calculations, not measured benchmarks; run `virtctl migrate` + `fio` on the Threadripper Talos cluster to record empirical p99 IOPS and convergence curves.

## 8. Primary Citations

- [Piraeus Datastore (`v2.11.0`) — Use Consistency Groups (Block `RWX` for KubeVirt vs. Filesystem `RWX` Restrictions)](https://piraeus.io/docs/v2.11.0/how-to/consistency-groups/)
- [Piraeus Datastore (`v2.12.1`) — Understanding Components (`linstor-csi-nfs-server`, `linstor-affinity-controller`, `ha-controller`)](https://piraeus.io/docs/v2.12.1/explanation/components/)
- [Piraeus Datastore (`v2.12.1`) — Changelog (`v2.10.0`–`v2.12.1`, `fsGroupPolicy: File`, `LINSTOR CSI 1.13.2`)](https://piraeus.io/docs/v2.12.1/CHANGELOG/)
- [Piraeus Datastore (`v2.12.1`) — Talos Linux Deployment Guide](https://piraeus.io/docs/v2.12.1/how-to/talos/)
- [LINBIT/drbd Issues Index (`#161` `allow-two-primaries` Live Migration Conflicting Write)](https://github.com/LINBIT/drbd/issues)
