# DRBD 9.3.5 & LINSTOR 1.35.2: Quorum Split-Brain Failure Modes, Mainline Kernel Push & NVMe/TCP Benchmarks (2026)

- **Slug**: `drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026`
- **Category**: Distributed Block Storage, Quorum Safety & Bare-Metal Benchmarks
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [DRBD 9.3.5 Quorum Witness & NUMA Tuning for Talos Homelab Starter](./drbd-935-quorum-witness-and-numa-tuning-for-talos-homelab-starter.md)
  - [LINSTOR 1.35.2, DRBD 9.3.4 & Piraeus 2.11 Consistency Groups, QoS & RWX (2026)](./linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026.md)
  - [OpenEBS Mayastor SPDK NVMe-oF on Talos Linux: CFS Throttling vs. LINSTOR/DRBD (2026)](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

By late **2026**, the LINBIT storage stack reached **DRBD `9.3.5`** (released Nov 18, 2026 alongside `9.2.21`), **LINSTOR `1.35.2`** (Sep 14, 2026), and **Piraeus Operator `2.12.0`** (Sep 17, 2026), while LINBIT actively worked to upstream **DRBD 9.3** into the mainline Linux kernel to replace the 8-year-stagnant in-tree `8.4.11` module ([LINBIT Mainline Kernel Blog — Apr 27, 2026](https://linbit.com/blog/working-to-put-drbd-9-in-the-mainline-linux-kernel/), [LINBIT Community DRBD Releases](https://forums.linbit.com/tag/drbd/5), [Open Source Block Storage Comparison — Oct 11, 2026](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)). While DRBD 9's 2-diskful + 1-diskless quorum tiebreaker eliminates STONITH requirements for single-Primary workloads, late-2026 field reports document concrete edge cases in `9.3.4` and `9.3.5` around dual-Primary witness rejoins, diskless-Primary resync stalls, and abrupt-reset `FIN-WAIT-1` socket leaks that operators must guard against before upgrading.

## 2. Architecture, Licensing & Mainline Upstreaming

- **Control Plane vs. Data Plane**: LINSTOR (`GPL-3.0`) orchestrates ordinary LVM or ZFS volumes on each node and wires DRBD (`GPL-2.0`) kernel-space block replication between them; volumes remain directly readable as local LVM/ZFS block devices even if LINSTOR is stopped ([Open Source Block Storage Comparison](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)).
- **Mainline Linux 9.3 Effort**: In-tree DRBD `8.4.11` diverged from out-of-tree DRBD 9 for eight years. LINBIT's upstreaming push targets mainline Linux (aimed around Linux `7.2` in fall 2026), subjecting DRBD 9.3 to independent kernel-maintainer review, exotic architecture testing, and upstream CI bots ([LINBIT Mainline Kernel Blog](https://linbit.com/blog/working-to-put-drbd-9-in-the-mainline-linux-kernel/)).
- **Quorum Model**: A 3-node topology (2 diskful + 1 lightweight diskless tiebreaker) prevents split-brain without hardware STONITH/fencing for single-Primary resources, supporting up to **1 PiB (1024 TiB)** per DRBD resource ([LINBIT Hardware Considerations](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/)).

## 3. Verified 2026 Failure Modes (`9.3.4` & `9.3.5`)

| Symptom | Affected Version | Verified Root Behavior & Mitigation |
| --- | --- | --- |
| **Dual-Primary diskless witness rejoin loop (`rv -10`)** | DRBD `9.3.4`, `drbd-utils 9.35.0`, LINSTOR `1.35.2`, kernel `7.2.6` | After a transient disconnect while two Primaries kept writing, both Primaries declined each other's cluster-wide state change for >20 min despite successful TLS/HMAC handshakes; demoting one Primary let the witness rejoin in 3s, while single-Primary resources reconnected automatically ([LINBIT Forum #1294](https://forums.linbit.com/t/drbd-9-3-4-bug-diskless-witness-cannot-rejoin-a-dual-primary-resource-both-primaries-decline-the-connect-rv-10-in-a-loop/1294)) |
| **`WFBitMapS` resync hang with diskless Primary** | DRBD `9.3.4` | Resync stalls in `WFBitMapS` when the active Primary is a diskless node ([LINBIT Community DRBD](https://forums.linbit.com/c/drbd/5)) |
| **Persistent timerless `FIN-WAIT-1` sockets** | DRBD `9.3.5` (Nov 25, 2026 report) | Abrupt peer resets can leave persistent timerless `FIN-WAIT-1` sockets on DRBD/LINSTOR hosts ([LINBIT Community DRBD](https://forums.linbit.com/tag/drbd/5)) |
| **RDMA bandwidth regression & RDMA2 testing** | DRBD `9.3.0` → `9.3.1` / `9.3.5` | Community reported RDMA regression between `9.3.0` and `9.3.1` and continued RDMA2 bandwidth validation on `9.3.5` in Dec 2026 ([LINBIT Community DRBD](https://forums.linbit.com/c/drbd/5)) |

## 4. Benchmarks & NVMe/TCP Storage Stack Comparison (Late 2026)

| System | Version (Oct 2026) | Replication & Engine | Resource Overhead & Constraints | Measured Latency / IOPS Notes |
| --- | --- | --- | --- | --- |
| **LINSTOR + DRBD** | `1.35.2` / DRBD `9.3.4`–`9.3.5` (Piraeus `2.12.0`) | Kernel block mirror on LVM/ZFS; 2 data + 1 diskless tiebreaker | Modest controller/satellite RAM; NUMA alignment of NVMe + NIC + CPU critical; 10 GbE (~1.25 GB/s) bottlenecks >8 GB/s NVMe under sync Protocol C | Lab 2-way sync 4K writes: `3.31 ms` → `6.07 ms` (`301` → `164` IOPS); reads stay local ([rscomputers-ks.com](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/), [LINBIT KB](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/)) |
| **OpenEBS Mayastor** | `2.12.2` (OpenEBS `4.6.2`) | User-space SPDK engine over **NVMe/TCP** | Reserves **2 free CPU cores + 1 GiB RAM + 2 GiB of 2 MiB hugepages** per storage node; requires kernel `5.15+` with `nvme-tcp`; Kubernetes-only | Designed for low-latency NVMe/TCP, but higher fixed CPU/hugepage floor than kernel DRBD ([rscomputers-ks.com](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)) |
| **Ceph RBD** | `20.2.4 Tentacle` | Distributed object store (CRUSH), 3 copies or EC | High ops effort; primary OSD forwards to 2 peers (slowest disk sets tail latency) | Best when unified block + file + object is required ([rscomputers-ks.com](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)) |
| **Longhorn** | `1.13.0` | Per-volume engine pods, Kubernetes-only | Low-to-medium ops; RWX via NFS | Simpler K8s UX, lower raw IOPS ceiling than kernel DRBD or SPDK ([rscomputers-ks.com](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)) |

## 5. Cross-Platform, Wasm/Android & Project Relevance

- **Homelab Threadripper / Talos Cluster**: Stick to **single-Primary** DRBD resources with a 2-diskful + 1-diskless quorum topology to avoid the `9.3.4` dual-Primary witness deadlock (`rv -10`), pin NVMe + NIC + CPU on the same NUMA node, and keep a `FIN-WAIT-1` socket watchdog if testing `9.3.5`.
- **Cloudflare / Edge vs. Bare-Metal**: Kernel DRBD + LINSTOR remains a bare-metal Linux / Talos / Incus storage primitive (not applicable to Wasm/Android/Workers); for `fleet` and `super` stateful services on homelab nodes, kernel DRBD avoids Mayastor's 2-core + 2 GiB hugepage reservation per node while preserving direct LVM/ZFS inspectability.

## 6. Verified Facts vs. Vendor Claims vs. Speculation

- **Verified**: Release dates and versions (`LINSTOR 1.35.2`, `Piraeus 2.12.0`, `DRBD 9.3.5`, `OpenEBS Mayastor 2.12.2`), dual-Primary witness `rv -10` loop report, `FIN-WAIT-1` report, and 2-way DRBD 4K sync latency measurements.
- **Vendor Guidance**: LINBIT's 64–128+ GB hyperconverged RAM sizing, NUMA co-location advice, and mainline Linux 7.2 target window.
- **Open Gap**: Independent head-to-head 25/100 GbE `fio` benchmarks comparing `DRBD 9.3.5` TCP vs. RDMA2 vs. `Mayastor 2.12.2` NVMe/TCP on identical Gen4/Gen5 NVMe hardware.

## 7. Primary Citations

- [Working to Put DRBD 9 in the Mainline Linux Kernel — LINBIT (Apr 27, 2026)](https://linbit.com/blog/working-to-put-drbd-9-in-the-mainline-linux-kernel/)
- [DRBD 9.3.4 Bug Report: Diskless Witness Cannot Rejoin Dual-Primary (`rv -10`) — LINBIT Community (Oct 18, 2026)](https://forums.linbit.com/t/drbd-9-3-4-bug-diskless-witness-cannot-rejoin-a-dual-primary-resource-both-primaries-decline-the-connect-rv-10-in-a-loop/1294)
- [LINBIT Community DRBD Release & Issue Index (Nov–Dec 2026)](https://forums.linbit.com/tag/drbd/5)
- [LINSTOR and DRBD Hardware Considerations — LINBIT KB](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/)
- [Open Source Block Storage: vSAN Alternatives Compared (Oct 11, 2026)](https://rscomputers-ks.com/open-source-block-storage-vsan-alternative/)
