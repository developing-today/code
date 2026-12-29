# DRBD 9.3.5 Quorum Witness & NUMA Tuning for Talos Homelab

- **Slug**: `drbd-935-quorum-witness-and-numa-tuning-for-talos-homelab-starter`
- **Category**: Homelab Storage Architecture & Operations
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (researched)
- **Last Researched**: `2026-12-26`
- **Next Refresh**: `2027-06-26`
- **Related Items**:
  - [DRBD 9.3.5 & LINSTOR 1.35.2: Quorum Split-Brain Failure Modes, Mainline Kernel Push & NVMe/TCP Benchmarks (2026)](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)
  - [Piraeus 2.11 NRI Volume QoS & DRBD 9.3.5 on Talos 1.15 Homelab Starter](./piraeus-211-nri-volume-qos-and-drbd-935-on-talos-115-homelab-starter.md)
  - [LINSTOR 1.35.2, DRBD 9.3.4 & Piraeus 2.11 Consistency Groups, QoS & RWX (2026)](./linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Building on [DRBD 9.3.5 & LINSTOR 1.35.2 (2026)](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md), this operational guide turns late-2026 DRBD `9.3.4`–`9.3.5` field findings and LINBIT's hardware sizing rules into a concrete **quorum, NUMA, and upgrade-watchdog runbook** for bare-metal **Talos Linux** and **Threadripper** homelab clusters running **Piraeus Operator `2.12.0`** + **LINSTOR `1.35.2`**:

1. **Enforce Single-Primary (`ReadWriteOnce`) Quorum Defaults**: Use 2 diskful replicas + 1 lightweight diskless witness to prevent split-brain without hardware STONITH while avoiding the verified `9.3.4` dual-Primary witness rejoin loop (`rv -10`) and diskless-Primary `WFBitMapS` resync hang ([LINBIT Forum #1294](https://forums.linbit.com/t/drbd-9-3-4-bug-diskless-witness-cannot-rejoin-a-dual-primary-resource-both-primaries-decline-the-connect-rv-10-in-a-loop/1294), [LINBIT Community DRBD](https://forums.linbit.com/c/drbd/5)).
2. **Co-Locate NVMe, NIC & DRBD Worker CPUs on One NUMA Node**: Eliminate cross-NUMA DMA/buffer copies on multi-chiplet Threadripper hosts and size replication links (25/40/100 GbE) to avoid 10 GbE (`~1.25 GB/s`) choking Gen4/Gen5 NVMe (`> 8 GB/s`) ([LINBIT Hardware Considerations](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/)).
3. **Deploy `9.3.5` Socket & Resync Watchdogs**: Monitor for stuck `WFBitMapS` resync states and persistent timerless `FIN-WAIT-1` sockets after abrupt peer resets ([LINBIT Community DRBD](https://forums.linbit.com/c/drbd/5)).

## 2. Quorum Witness Architecture & Single-Primary Guardrails

DRBD 9 supports up to **1 PiB (1024 TiB)** per resource and achieves automatic split-brain prevention with a minimum of **3 nodes**: 2 diskful storage nodes plus 1 diskless tiebreaker (witness) node ([LINBIT Hardware Considerations](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/)). Importantly, LINBIT confirms that **the diskless tiebreaker does not need to match the hardware specifications of the diskful nodes**—making a low-power third node (or control-plane node) viable in a 2-heavy-node Threadripper homelab.

| Policy / Topology Choice       | Recommended Setting                                                                                                                          | Failure Mode Prevented                                                                                                                                                                                                                                                                                                                                 |
| :----------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------- | :----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Access Mode / Primary Role** | **Single-Primary (`ReadWriteOnce`)** default; restrict dual-Primary strictly to brief KubeVirt live-migration windows                        | Prevents DRBD `9.3.4` dual-Primary witness rejoin deadlock (`rv -10` loop lasting >20 min despite TLS/HMAC handshakes; demoting one Primary unblocks rejoin in ~3 s) ([LINBIT Forum #1294](https://forums.linbit.com/t/drbd-9-3-4-bug-diskless-witness-cannot-rejoin-a-dual-primary-resource-both-primaries-decline-the-connect-rv-10-in-a-loop/1294)) |
| **Primary Placement**          | Prefer diskful node affinity for active Primaries; avoid long-lived diskless Primaries during resync                                         | Mitigates DRBD `9.3.4` `WFBitMapS` resync hang observed when the active Primary is diskless ([LINBIT Community DRBD](https://forums.linbit.com/c/drbd/5))                                                                                                                                                                                              |
| **Local Disk Layout**          | Single-disk JBOD / LVM-thin / ZFS (relying on DRBD failover) or RAID 10; **avoid parity RAID (RAID 5/6)** for latency-sensitive sync volumes | Avoids parity write penalty compounding synchronous Protocol C replication latency ([LINBIT Hardware Considerations](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/))                                                                                                                                                         |
| **Quorum Tiebreaker**          | 2 diskful + 1 diskless witness (`auto-promote: yes`, `quorum: majority`, `on-no-quorum: io-error`)                                           | Prevents silent split-brain on network partition without requiring IPMI/STONITH fencing                                                                                                                                                                                                                                                                |

## 3. Threadripper & Bare-Metal NUMA, PCIe & Network Sizing

On multi-CCD / multi-NUMA AMD Threadripper or EPYC hosts, mismatched PCIe slot topology silently degrades DRBD throughput and tail latency ([LINBIT Hardware Considerations](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/)):

- **NUMA Co-Location Rule**: Verify via `lstopo` / `/sys/bus/pci/devices/<bdf>/numa_node` that the **NVMe storage devices**, the **dedicated replication NIC**, and the **CPU cores handling DRBD worker threads** reside on the **same NUMA node**. Crossing NUMA boundaries forces inter-socket/inter-die buffer copies on every replicated I/O.
- **Network vs. NVMe Bandwidth Ratio**: A high-end single NVMe drive sustains **> 8 GB/s**, whereas a single **10 GbE** link delivers only **~1.25 GB/s** in real terms. Under synchronous Protocol C replication, 10 GbE immediately becomes the hard ceiling; LINBIT recommends **25, 40, or 100 GbE** (ideally dual-port bonded) to match NVMe throughput ([LINBIT Hardware Considerations](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/)).
- **CPU & Memory Sizing**: Higher CPU clock speed accelerates single- or low-thread replication paths, while higher core counts scale many concurrent DRBD resources. Allocate **>= 64 GB RAM** per diskful node (**128 GB+** for hyperconverged workloads, scaling to **256–1024 GB** on dense hyperconverged nodes), with a dedicated OS SSD separate from DRBD data pools ([LINBIT Hardware Considerations](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/)).

## 4. `DRBD 9.3.5` Upgrade Watchdogs & Observability (Talos Linux)

Because Talos Linux is immutable (no SSH, no ad-hoc shell patching), proactive Prometheus alerting via `drbd-reactor` / `linstor-satellite` metrics and node socket exporters is essential when rolling to `DRBD 9.3.5`:

| Watchdog Check                         | Signal / Condition                                                                                                  | Actionable Response                                                                                                                                                                                                                       |
| :------------------------------------- | :------------------------------------------------------------------------------------------------------------------ | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Stuck `WFBitMapS` Resync**           | Any DRBD peer connection remains in `WFBitMapS` for `> 120 s`                                                       | Inspect whether active Primary is diskless; fail over Primary to a diskful peer before forcing disconnect/reconnect ([LINBIT Community DRBD](https://forums.linbit.com/c/drbd/5))                                                         |
| **Timerless `FIN-WAIT-1` Socket Leak** | Persistent `FIN-WAIT-1` TCP sockets on DRBD replication ports (`7000`–`7999`) after an abrupt node reset/power loss | Known `DRBD 9.3.5` field report (Nov 23, 2026); alert immediately so stuck peer connections are recycled rather than silently halting replication ([LINBIT Community DRBD](https://forums.linbit.com/c/drbd/5))                           |
| **Quorum Loss / Out-of-Sync Blocks**   | `drbd_resource_quorum == 0` or `drbd_device_out_of_sync_KiB > 0` for `> 5 m`                                        | Verify witness connectivity and 10/25 GbE link flap counters before allowing automated node reboots                                                                                                                                       |
| **Transport Selection (TCP vs. RDMA)** | Validate TCP baseline before enabling RDMA2                                                                         | Community tracked RDMA regressions (`9.3.0` → `9.3.1`) and ongoing `9.3.5` RDMA2 validation in Dec 2026; keep TCP as default on Talos until verified on target NIC firmware ([LINBIT Community DRBD](https://forums.linbit.com/c/drbd/5)) |

## 5. Epistemic Verification Notes

- **Verified Facts**:
  - NUMA co-location of NVMe + NIC + CPU, `> 8 GB/s` NVMe vs. `~1.25 GB/s` 10 GbE bottleneck, `1 PiB` (`1024 TiB`) max resource size, 3-node quorum with lower-spec diskless tiebreaker, RAID 10/JBOD vs. parity RAID trade-offs, and 64–128+ GB (up to 256–1024 GB hyperconverged) RAM guidance are verified directly from [LINBIT Hardware Considerations](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/).
  - DRBD `9.3.4` dual-Primary witness `rv -10` loop (`#1294`), `9.3.4` diskless-Primary `WFBitMapS` hang (Oct 4, 2026), `9.3.5` persistent timerless `FIN-WAIT-1` sockets (Nov 23, 2026), and `9.3.5` RDMA2 testing (Dec 2, 2026) are verified from [LINBIT Community DRBD](https://forums.linbit.com/c/drbd/5).
- **Vendor / Operator Guidance**:
  - LINBIT's minimum `8+ core, 2.0+ GHz` and `64–128 GB` RAM recommendations represent vendor production baselines; smaller homelab tiebreaker nodes can safely run well below diskful node specs.
- **Speculation / Open Verification**:
  - Exact Talos `1.15` + `DRBD 9.3.5` `drbdadm` CPU-mask pinning gains on Drew's Threadripper homelab hardware have not yet been benchmarked directly with `fio`.

## 6. Concrete Relevance to `developing-today/code` (`id`, Roc, Launchpad, Super, Fleet)

- **`Fleet` & Bare-Metal Talos Homelab**: Gives `Fleet` stateful workloads (PostgreSQL, NATS, `id` blob mirrors, self-hosted CI runners) a clean, low-overhead replicated block layer without Mayastor's per-node SPDK core/hugepage tax, while guarding against the exact `9.3.4`/`9.3.5` edge cases.
- **`id`, `Launchpad` & `Super`**: Local-first `id` nodes and `Launchpad` build caches running on bare-metal Kubernetes benefit from single-Primary `ReadWriteOnce` volumes with instant local reads and direct LVM/ZFS inspectability during disaster recovery (kernel DRBD is bare-metal Linux only; not applicable to Wasm/Android clients).

## 7. Primary Citations & Links

- [LINBIT Knowledge Base — LINSTOR and DRBD Hardware Considerations](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/)
- [LINBIT Community — DRBD Category & Late-2026 Issue Reports (`9.3.4` / `9.3.5`)](https://forums.linbit.com/c/drbd/5)
- [LINBIT Community `#1294` — DRBD `9.3.4` Dual-Primary Diskless Witness Rejoin Loop (`rv -10`)](https://forums.linbit.com/t/drbd-9-3-4-bug-diskless-witness-cannot-rejoin-a-dual-primary-resource-both-primaries-decline-the-connect-rv-10-in-a-loop/1294)
