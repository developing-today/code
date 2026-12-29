---
slug: drbd-935-linstor-tiebreaker-quorum-and-nvme-of-for-talos-homelab
title: "Designing a 3-Node DRBD 9.3.5 + LINSTOR Tiebreaker Quorum & NVMe/TCP Layout for Talos Homelab Nodes"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-24"
next_refresh_at: "2027-03-24"
related_items:
  - drbd-935-linstor-and-linbit-sds-nov-2026-quorum-tiebreaker-handoff-nvme-of-gateways-and-drbd-reactor-ha-2026.md
  - drbd-93-mainline-linux-kernel-impact-on-nixos-and-talos.md
  - talos-linux-114-to-115-hypervisor-and-kubernetes-136-dra-user-namespaces-ga-2026.md
  - ../software-tools/linstor-csi-rwx-dual-primary-kubevirt.md
---

# Designing a 3-Node `DRBD 9.3.5` + `LINSTOR` Tiebreaker Quorum & `NVMe/TCP` Layout for `Talos` Homelab Nodes

## Executive Summary

For a 3-node bare-metal **Threadripper `Talos Linux`** cluster running stateful `Fleet`/`Super` workloads (`PostgreSQL`/`CloudNativePG`, `SpiceDB`, `NATS`, and `KubeVirt` VMs), a **2-replica + 1-diskless-tiebreaker** `DRBD 9` + `LINSTOR` (Piraeus Operator `v2.12.1`) topology delivers majority-quorum split-brain safety while reclaiming **50% more usable NVMe capacity** and cutting raw NVMe write amplification by **33%** compared to 3-way diskful replication. However, two primary-source findings as of late 2026 directly constrain rollout:

1. **Talos `drbd` system extension lag**: Sidero's `siderolabs/extensions` `drbd` container packages track slightly behind upstream LINBIT tarballs (`DRBD 9.3.1` in Talos `v1.13.0`, `DRBD 9.3.3` in Talos `v1.14.0-rc.2`), while `Piraeus Operator v2.12.1` (Oct 28, 2026) ships `LINSTOR 1.35.3` and `LINSTOR CSI 1.13.2` (with `DRBD 9.3.4` in its default loader image). Because Talos strips kernel headers and `systemd`, the `LinstorSatelliteConfiguration` must disable `drbd-module-loader` and `drbd-shutdown-guard` and pre-load `drbd` (`usermode_helper=disabled`) and `drbd_transport_tcp` via the Talos machine config.
2. **Active `DRBD 9.3.4`/`9.3.5` resync & diskless edge-case bugs**: Upstream `LINBIT/drbd` issues (`#168`, `#170`, `#171`, `#173`, `#174`) document concrete `9.3.4`/`9.3.5` regressions—including full-bitmap resyncs when a hard-reset Secondary rejoins two peers (`#168`), Protocol A `on-congestion pull-ahead` `"Wrong magic value"` errors (`#170`), and a diskless Secondary minting a new current UUID on read (`#171`). On a 3-node LAN homelab cluster, staying on **Protocol C** (synchronous) over dedicated 10/25 GbE links and testing hard-reset rejoin behavior before promoting `9.3.5` avoids the worst WAN/Protocol A failure modes.

## Architecture, Quorum Mechanics & Talos Integration

### 2-Replica + Diskless Tiebreaker vs. 3-Replica Diskful (3-Node Cluster)

In a 3-node cluster (`node-a`, `node-b`, `node-c`) with `placeCount: 2`, LINSTOR automatically places a **diskless `TieBreaker`** resource on the third node so every volume has 3 DRBD peers and a strict majority quorum of `2/3`:

| Metric (3-Node Cluster, 4 TB NVMe/node = 12 TB Raw) | `placeCount: 2` + 1 Diskless Tiebreaker                                                                 | `placeCount: 3` (All Diskful)                                                                                   |
| --------------------------------------------------- | ------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------- |
| **Usable Raw Capacity (before thin-pool reserve)**  | **6.0 TB** (50% efficiency)                                                                             | **4.0 TB** (33.3% efficiency)                                                                                   |
| **NVMe Write Amplification (Cluster-Wide)**         | **2×** host writes (+ minimal metadata/quorum)                                                          | **3×** host writes across all 3 NVMe pools                                                                      |
| **Replication Network Bandwidth per Write**         | **1×** peer wire write (from local Primary)                                                             | **2×** peer wire writes (fan-out to 2 Secondaries)                                                              |
| **Fault Tolerance (Node Loss)**                     | Survives **1 node loss** (either diskful or tiebreaker) with full quorum                                | Survives **1 node loss** with 2 remaining diskful copies; survives 2nd failure only with manual quorum override |
| **Rebuild / Resync Exposure on Diskful Loss**       | **Zero redundancy** while failed diskful node is down (1 diskful + 1 diskless = quorum kept, no mirror) | **1 mirror remains** while failed node is down                                                                  |
| **Best Workload Tier**                              | General stateful apps, build caches, dev/staging DBs, VM root disks with S3/R2 backups                  | Critical control-plane state (`SpiceDB`, primary `PostgreSQL`, `OpenBao`)                                       |

- **Dynamic Tiebreaker Handoff**: When a diskful primary crashes and Kubernetes schedules the pod onto the 3rd node (or a 4th compute node) as a diskless primary, LINSTOR recognizes the new diskless peer satisfies quorum and safely retires any redundant tiebreaker without dropping quorum.
- **Piraeus `v2` Quorum Safety Defaults**: Per Piraeus Datastore documentation ([Upgrades](https://piraeus.io/docs/v2.7.0/how-to/upgrade/), [Components](https://piraeus.io/docs/v2.12.1/explanation/components/)), Piraeus Operator v2 configures `DrbdOptions/auto-quorum: suspend-io`, `DrbdOptions/Resource/on-no-data-accessible: suspend-io`, and `DrbdOptions/Resource/on-suspended-primary-outdated: force-secondary`, paired with the **`ha-controller` DaemonSet** that listens for DRBD quorum-loss events and evicts stuck pods so workloads reschedule cleanly onto quorum-healthy nodes.

### Mandatory Talos Linux Machine Config & Piraeus v2 Overrides

Per the official [Piraeus Datastore Talos Linux Guide (`v2.12.1`)](https://piraeus.io/docs/v2.12.1/how-to/talos/), Talos is immutable, read-only under `/etc/lvm/*`, ships no kernel headers, and has no `systemd`. Every Talos node running LINSTOR Satellites requires:

1. **Image Factory Schematic**: Bake `siderolabs/drbd` (plus `siderolabs/zfs` if using ZFS thin pools) into the Talos install/upgrade schematic. Pin the schematic ID in GitOps so OS upgrades never drop the `drbd` kernel module.
2. **Kernel Module Pre-loading** (`machine.kernel.modules`):
   - `drbd` with parameter `usermode_helper=disabled` (mandatory in container environments; verify via `talosctl read /sys/module/drbd/parameters/usermode_helper`)
   - `drbd_transport_tcp`
   - Storage-pool modules explicitly listed because Satellites cannot `modprobe` on Talos: `dm-thin-pool` (for `LVM_THIN`), `dm-snapshot` (for LVM snapshots), `dm-writecache`/`dm-cache` (if using cache layers), or `zfs`.
3. **`LinstorSatelliteConfiguration` Patch**:
   - Delete `drbd-module-loader` and `drbd-shutdown-guard` init containers.
   - Delete `run-systemd-system`, `run-drbd-shutdown-guard`, `systemd-bus-socket`, `lib-modules`, and `usr-src` volumes.
   - Replace read-only `/etc/lvm` with a `talos-lvm-config` ConfigMap enabling LVM metadata backups (`backup = 1`, `archive = 1`) backed by hostPaths `/var/etc/lvm/backup` and `/var/etc/lvm/archive`.
4. **Host Networking for DRBD Replication**: Because DRBD devices inherit the network namespace of the `linstor-satellite` Pod, enable host networking (or dedicated replication VLAN interfaces) so DRBD replication survives Satellite Pod restarts and avoids pod-CNI encapsulation overhead.

### `NVMe/TCP` (`NVMe-oF`) Gateways & `DRBD Reactor` HA

- **Role in a 3-Node Cluster**: Within Kubernetes, `LINSTOR CSI` attaches volumes natively via local DRBD devices or diskless DRBD clients (`drbd_transport_tcp`). **`NVMe/TCP` (`NVMe-oF`)** via `DRBD Reactor` (or LINSTOR's NVMe-oF target/initiator layer) is most valuable when exposing replicated Threadripper NVMe pools to **external non-Kubernetes hosts** (e.g., Apple Silicon dev workstations, Nix builders, or an `XCP-ng` hypervisor) with automated HA VIP failover.
- **LINSTOR 1.35 / Piraeus `v2.12.1` Operational Notes**: Piraeus `v2.12.1` (Oct 28, 2026) added automatic restarts for `drbd-reactor` if its metrics endpoint stops responding, automatic Satellite/Controller TLS certificate rotation (`v2.12.0`), and `LinstorCluster.spec.maxConcurrentEvacuations` (`v2.11.0`) to bound simultaneous node-drain resync storms.

## Trade-Offs & Failure Modes

1. **Full-Bitmap Resync on Secondary Hard Reset (`LINBIT/drbd#168`)**: Reported on `DRBD 9.3.4` and `9.3.5`, when a Secondary node is hard-reset and reconnects to both peers in parallel while already `SyncTarget` of one peer, the Primary can set the entire bitmap (`SYNC_SOURCE_SET_BITMAP`), turning a `~19 MiB` delta on a `120 GiB` volume into a full-volume resync (`~24 minutes` at `84 MB/s`). _Mitigation_: use `LinstorCluster.spec.maxConcurrentEvacuations: 1`, prefer graceful `kubectl drain` over hard power-offs, and monitor upstream fixes before upgrading past `9.3.3` on Talos.
2. **Protocol A Congestion Framing Bug (`LINBIT/drbd#170`) & Confirm-Before-Complete (`#173`)**: `DRBD 9.3.4`/`9.3.5` exhibits `"Wrong magic value"` `ProtocolError` disconnects under Protocol A `on-congestion pull-ahead`. _Mitigation_: use **Protocol C** exclusively inside the homelab LAN; never run Protocol A `pull-ahead` on `9.3.4`/`9.3.5`.
3. **Diskless Secondary UUID Minting (`LINBIT/drbd#171`)**: Reported on `9.3.4`/`9.3.5` where a diskless Secondary mints a new current UUID on read, causing both UpToDate diskful peers to outdate themselves. _Mitigation_: avoid reading directly from diskless Secondaries, keep `ha-controller` active, and verify Talos extension version parity (`9.3.3` vs. patched `9.3.6+`) before upgrading.
4. **Simultaneous Dual-Link Loss & Single-NIC Saturation**: Losing both peer links simultaneously forces quorum loss (`suspend-io`). Separate DRBD replication onto a dedicated 10/25 GbE VLAN or LACP bond away from `etcd` Raft traffic.

## Cross-Platform, Wasm & Android Implications

- Bare-metal Linux kernel (`x86_64`/`aarch64`) storage plane; Wasm and Android (`Launchpad`) clients never touch DRBD directly, but depend on its tail-latency stability and zero-split-brain guarantees whenever `Super` or `Fleet` services persist state on homelab Talos nodes.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Fleet` (Homelab Threadripper Cluster)**: Use **two StorageClasses** on Talos + Piraeus `v2.12.1`: `linstor-r2-tiebreaker` (`placeCount: 2` + automatic diskless tiebreaker) for general `Fleet` workers, Nix build caches, and KubeVirt VMs; and `linstor-r3-critical` (`placeCount: 3`) for `SpiceDB`, `PostgreSQL`, and `OpenBao` where losing one diskful node must not leave zero mirrors.
- **`Super`**: Pair `linstor-r3-critical` (or `CloudNativePG` local-PV replication on `linstor-r2-tiebreaker` with `allowRemoteVolumeAccess: "false"`) with S3/R2 snapshot shipping so homelab `Super` state survives even a 2-node power/hardware incident.
- **`id` & `Launchpad`**: Reliable DRBD quorum + `ha-controller` eviction keeps homelab `id` relay/hosted-sync testbeds available during rolling Talos OS upgrades without corrupting local-first SQLite/event-log fixtures.
- **`Roc`**: Expose shared Nix/Roc build artifacts to non-K8s homelab workstations via `DRBD Reactor` `NVMe/TCP` or `NFSv4` gateways rather than running fragile single-node NFS exports.

## Cross-Links

- Upstream release context: [DRBD 9.3.5, LINSTOR & LINBIT SDS (Nov 2026)](drbd-935-linstor-and-linbit-sds-nov-2026-quorum-tiebreaker-handoff-nvme-of-gateways-and-drbd-reactor-ha-2026.md)
- Kernel upstreaming context: [DRBD 9.3 Mainline Linux Kernel Impact on NixOS & Talos](drbd-93-mainline-linux-kernel-impact-on-nixos-and-talos.md)
- Talos OS baseline: [Talos Linux 1.14 to 1.15 & Kubernetes 1.36 GA](talos-linux-114-to-115-hypervisor-and-kubernetes-136-dra-user-namespaces-ga-2026.md)
- KubeVirt RWX companion: [LINSTOR CSI `ReadWriteMany` Block Volumes & DRBD 9 Dual-Primary for KubeVirt](../software-tools/linstor-csi-rwx-dual-primary-kubevirt.md)

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Talos `Piraeus v2.12.1` configuration (`usermode_helper=disabled`, `drbd_transport_tcp`, `dm-thin-pool`, `/var/etc/lvm/*`, deleting `drbd-module-loader`/`drbd-shutdown-guard` and systemd volumes), Piraeus `v2.12.1` component versions (`LINSTOR 1.35.3`, `LINSTOR CSI 1.13.2`, `kTLS-utils 1.5.0`, `maxConcurrentEvacuations`, `drbd-reactor` auto-restart), `siderolabs/extensions` shipping `DRBD 9.3.1` (`v1.13.0`) and `9.3.3` (`v1.14.0-rc.2`), and upstream `LINBIT/drbd` issues `#168`, `#170`, `#171`, `#173`, `#174` are verified directly from `piraeus.io`, `github.com/siderolabs/extensions`, and `github.com/LINBIT/drbd/issues`.
- **Vendor Claims**: LINBIT's dynamic diskless tiebreaker handoff and seamless `NVMe/TCP` HA failover behavior are vendor-documented capabilities; validate actual failover duration under simulated NIC unplugging on the Threadripper cluster.
- **Speculation**: Exact timeline for `siderolabs/extensions` to bump from `DRBD 9.3.3` to a `9.3.5+` or `9.3.6` release that resolves `#168`/`#171` is unconfirmed; track `siderolabs/extensions` release discussions before cutting a Talos schematic upgrade.

## Primary Citations

- [Piraeus Datastore (`v2.12.1`) — How to Load DRBD on Talos Linux](https://piraeus.io/docs/v2.12.1/how-to/talos/)
- [Piraeus Datastore (`v2.12.1`) — Changelog (`LINSTOR 1.35.3`, `LINSTOR CSI 1.13.2`, `DRBD Reactor`)](https://piraeus.io/docs/v2.12.1/CHANGELOG/)
- [Piraeus Datastore (`v2.12.1`) — Understanding Components (`ha-controller`, `linstor-satellite`, `linstor-csi-nfs-server`)](https://piraeus.io/docs/v2.12.1/explanation/components/)
- [Sidero Labs `extensions` — `v1.14.0-rc.2` (`DRBD 9.3.3`)](https://github.com/siderolabs/extensions/discussions/1218)
- [LINBIT/drbd Issue #168 — `9.3.4`/`9.3.5` Full-Bitmap Resync on Rejoining Secondary](https://github.com/LINBIT/drbd/issues/168)
- [LINBIT/drbd Issue #170 — `9.3.4`/`9.3.5` Protocol A `pull-ahead` `"Wrong magic value"`](https://github.com/LINBIT/drbd/issues/170)
- [LINBIT LINSTOR User Guide (`1.0`) — Resources, Diskless Tiebreakers & NVMe-oF](https://linbit.com/drbd-user-guide/linstor-guide-1_0-en/)
