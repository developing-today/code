# OpenEBS Mayastor (2026): Rust + SPDK NVMe-oF Kubernetes Storage on Talos Linux, CFS Throttling & LINSTOR/DRBD Comparison

- **Slug**: `openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (Deep Dive)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-03-23`
- **Related Items**: [`openebs-mayastor-spdk-vs-linstor-drbd-on-talos-threadripper-homelab-starter.md`](./openebs-mayastor-spdk-vs-linstor-drbd-on-talos-threadripper-homelab-starter.md), [`cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md`](./cloudnativepg-130-with-pgvector-and-linstor-on-talos-homelab.md), [`kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md`](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md)
- **Tracking**: `Refs #20785`

## Executive Summary

OpenEBS Mayastor is a CNCF-ecosystem, Rust-written, userspace replicated block storage engine for Kubernetes built on **Intel SPDK** and **NVMe-over-Fabrics (NVMe-oF / NVMe-TCP)** ([OneUptime Mar/May 2026](https://oneuptime.com/blog/post/2026-03-03-use-mayastor-storage-on-talos-linux/view), [Deviqon Apr 2026](https://www.deviqon.com/blog/post/deploying-openebs-mayastor-talos-linux)). Unlike kernel-space DRBD/LINSTOR or Ceph, Mayastor bypasses the Linux kernel block layer by polling dedicated NVMe devices directly from userspace using HugePages and pinned cores, exposing synchronously replicated volumes (`repl: 3`, optional `local: true` local-read affinity) over NVMe-TCP. While compelling on NVMe-heavy Talos Linux clusters, 2026 production deployments highlight sharp operational constraints: Talos-specific Helm overrides (`initContainers.enabled: false`, `iova-mode=pa`), **Kubernetes CFS CPU-quota throttling spikes caused by SPDK busy-polling**, a strict one-`DiskPool`-per-node model, and **mandatory `kubectl mayastor drain` workflows** to prevent silent data loss during node maintenance ([Deviqon Apr 2026](https://www.deviqon.com/blog/post/deploying-openebs-mayastor-talos-linux)).

## Architecture & Talos Linux Mechanics

1. **Userspace SPDK I/O Engine & NVMe-oF Data Plane**:
   - Each storage node runs an `io-engine` pod with direct NVMe access (`2+` dedicated CPU cores, `2 GiB` of `2 MiB` HugePages = `1024 × 2MiB`, SSE4.2+ CPUs) ([OneUptime Mar/May 2026](https://oneuptime.com/blog/post/2026-03-03-use-mayastor-storage-on-talos-linux/view), [Deviqon Apr 2026](https://www.deviqon.com/blog/post/deploying-openebs-mayastor-talos-linux)).
   - **One Pool Per Node (`DiskPool`)**: Unlike Ceph's cluster-wide pool abstraction, Mayastor enforces one `DiskPool` per node; synchronous replication (`repl: 3`) is orchestrated strictly at the Volume layer over `protocol: 'nvmf'` (NVMe-over-TCP). Setting `local: 'true'` prioritizes reads from a co-located replica when scheduled on the same node ([Deviqon Apr 2026](https://www.deviqon.com/blog/post/deploying-openebs-mayastor-talos-linux)).
2. **Talos Linux Production Requirements**:
   - Because Talos Linux is immutable and compiles `nvme-tcp` directly into its kernel rather than shipping loadable `.ko` modules, standard Mayastor Helm init containers fail unless overridden with **`initContainers.enabled: false`** and **`envcontext: "iova-mode=pa"`** for physical-address IOVA translation ([Deviqon Apr 2026](https://www.deviqon.com/blog/post/deploying-openebs-mayastor-talos-linux)).
   - Persistent NVMe paths must be discovered via `talosctl -n <node-ip> get disks` / `/dev/disk/by-id/` and paired with Talos machine-config HugePages sysctls.

## Design Trade-Offs & Failure Modes

| Dimension         | OpenEBS Mayastor (SPDK / NVMe-oF)                                     | LINSTOR / DRBD 9.3 (Kernel-Space)                                    | Trade-Off                                                                                            |
| :---------------- | :-------------------------------------------------------------------- | :------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------- |
| Data plane        | Userspace Rust + SPDK busy-polling over NVMe-TCP                      | Linux kernel DRBD module (`drbd` + `linstor`)                        | Mayastor eliminates kernel context switches on fast NVMe, but burns dedicated CPU cores continuously |
| Resource floor    | >= 3 NVMe nodes, 2+ dedicated cores, 2 GiB HugePages/node             | Lightweight idle CPU; no HugePages floor; works on SATA/NVMe/LVM/ZFS | LINSTOR/DRBD fits smaller/heterogeneous homelab nodes much more comfortably                          |
| Talos integration | Built-in `nvme-tcp` kernel support, needs Helm initContainer override | Requires Talos DRBD system extension (via Image Factory)             | Mayastor avoids out-of-tree kernel module extensions, but imposes strict SPDK CPU/HugePage tuning    |
| Node maintenance  | **Must** use `kubectl mayastor cordon/drain` + wait for `3/3 Online`  | Piraeus Operator + DRBD quorum/tiebreaker + LINSTOR evacuate         | Standard `kubectl drain` can cause data loss on Mayastor if multiple replicas drop                   |

### Key Failure Modes

- **SPDK Busy-Polling vs. Kubernetes CFS Throttling**: SPDK continuously polls NVMe queues even at zero IOPS. If Kubernetes assigns a CPU `limit` (CFS quota) to `io-engine`, polling rapidly exhausts the quota, causing `nr_throttled` spikes in `/sys/fs/cgroup/cpu/cpu.stat` and severe tail-latency stalls ([Deviqon Apr 2026](https://www.deviqon.com/blog/post/deploying-openebs-mayastor-talos-linux)). Storage pods require guaranteed/pinned CPU management without restrictive CFS throttling.
- **Data Loss from Standard `kubectl drain`**: Standard `kubectl drain` is unaware of Mayastor replica geometry; draining two nodes sequentially before `kubectl mayastor get volume <id>` finishes `REBUILDING` back to `Online` (`3/3`) risks immediate volume outage or data loss ([Deviqon Apr 2026](https://www.deviqon.com/blog/post/deploying-openebs-mayastor-talos-linux)).
- **Idle Power & Core Tax in Homelabs**: Dedicating 2+ continuously spinning SPDK cores per node increases idle wattage and heat on Threadripper/homelab clusters compared to interrupt-driven kernel DRBD.

## Benchmarks, Verified Facts vs. Claims

- **Verified Facts**:
  - Talos Linux requires `initContainers.enabled: false`, `envcontext: "iova-mode=pa"`, `2 GiB` (`1024 × 2MiB`) HugePages, `2+` dedicated CPU cores per storage node, and `kubectl mayastor cordon/drain` maintenance procedures ([OneUptime Mar/May 2026](https://oneuptime.com/blog/post/2026-03-03-use-mayastor-storage-on-talos-linux/view), [Deviqon Apr 2026](https://www.deviqon.com/blog/post/deploying-openebs-mayastor-talos-linux)).
  - SPDK busy-polling triggers Kubernetes CFS `nr_throttled` latency spikes when CPU limits are misconfigured ([Deviqon Apr 2026](https://www.deviqon.com/blog/post/deploying-openebs-mayastor-talos-linux)).
- **Claims Requiring Homelab Benchmarking**:
  - Real-world 4K random IOPS, p99 write latency, and idle power draw delta between Mayastor (`repl: 3`, `local: true`) and LINSTOR/DRBD `9.3` on our Threadripper + NVMe Talos cluster should be measured with `fio` before migrating stateful workloads (e.g., CloudNativePG).

## Cross-Platform, Wasm & Android Implications

- Pure Linux/Kubernetes infrastructure storage layer (x86-64 SSE4.2+ / ARM64 Linux nodes with NVMe). Not applicable to Wasm or Android directly, though it backs the stateful control-plane databases (`CloudNativePG`, `SpiceDB`, `OpenFGA`) serving `id` and `Fleet` clients.

## Relevance to `developing-today/code`

- **Homelab Threadripper + Talos Cluster**: Provides the cleanest **no-out-of-tree-kernel-module** alternative to Piraeus/LINSTOR/DRBD on Talos Linux if we ever want to drop custom DRBD Image Factory extensions—at the cost of dedicated SPDK cores, 2 GiB HugePages per node, and stricter drain automation.
- **Next Action**: See head-to-head homelab evaluation plan [`openebs-mayastor-spdk-vs-linstor-drbd-on-talos-threadripper-homelab-starter.md`](./openebs-mayastor-spdk-vs-linstor-drbd-on-talos-threadripper-homelab-starter.md).

## Primary Sources

- [Deploying OpenEBS Mayastor on Talos Linux: A Production Guide — Deviqon (Apr 20, 2026)](https://www.deviqon.com/blog/post/deploying-openebs-mayastor-talos-linux)
- [How to Use Mayastor Storage on Talos Linux — OneUptime (Mar 3 / Updated May 16, 2026)](https://oneuptime.com/blog/post/2026-03-03-use-mayastor-storage-on-talos-linux/view)
