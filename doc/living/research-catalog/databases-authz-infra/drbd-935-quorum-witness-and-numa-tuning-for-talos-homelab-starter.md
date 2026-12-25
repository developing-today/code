# Starter Draft: DRBD 9.3.5 Quorum Witness & NUMA Tuning for Talos Homelab

- **Slug**: `drbd-935-quorum-witness-and-numa-tuning-for-talos-homelab-starter`
- **Category**: Homelab Storage Architecture & Operations
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [DRBD 9.3.5 & LINSTOR 1.35.2: Quorum Split-Brain Failure Modes, Mainline Kernel Push & NVMe/TCP Benchmarks (2026)](./drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026.md)
  - [Piraeus 2.11 NRI Volume QoS & DRBD 9.3.5 on Talos 1.15 Homelab Starter](./piraeus-211-nri-volume-qos-and-drbd-935-on-talos-115-homelab-starter.md)
- **Tracking**: `Refs #20785`

## Seed Notes & Actionable Checklist

1. **Enforce Single-Primary Default**: Keep LINSTOR/Piraeus StorageClasses on single-Primary (`ReadWriteOnce`) with 2 diskful + 1 diskless witness to avoid the DRBD `9.3.4` dual-Primary witness rejoin loop (`rv -10`).
2. **NUMA Co-Location Audit**: On Threadripper homelab nodes, verify NVMe PCIe lanes, 10/25 GbE NICs, and DRBD worker CPUs share the same NUMA domain per [LINBIT Hardware Considerations](https://kb.linbit.com/linstor/linstor-and-drbd-hardware-considerations/).
3. **Socket & Resync Watchdogs**: Add Prometheus alerts for stuck `WFBitMapS` resync states and timerless `FIN-WAIT-1` sockets when upgrading to `DRBD 9.3.5`.
