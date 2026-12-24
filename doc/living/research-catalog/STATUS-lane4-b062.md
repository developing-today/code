# Research Library Status — Lane 4 Batch `lane4-b062`

- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b062` (`research-library-lane4-b062-v1`)
- **Timestamp**: `2026-12-24T15:06:00Z`
- **Base Commit**: `ce966763fb742b93caa74b6a7704f64c77d67862`
- **Tracking**: `Refs #20785`

## Completed This Batch

| Slug | Category | Lane | Status | Last Researched | Next Refresh | Related Items | Issue / PR | Key Takeaways | Gaps |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026` | Distributed Block Storage | `databases-authz-infra` | `r2` (new) | `2026-12-24` | `2027-06-24` | `drbd-935-quorum-witness-and-numa-tuning-for-talos-homelab-starter`, `linstor-1352-drbd-934-piraeus-211-consistency-groups-qos-and-rwx-2026`, `openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026` | `Refs #20785` | DRBD 9.3.5 (Nov 18, 2026), LINSTOR 1.35.2, Piraeus 2.12.0, mainline Linux 9.3 upstreaming; dual-Primary witness `rv -10` loop, `WFBitMapS` diskless-Primary stall, `FIN-WAIT-1` reset leak, and 2-way DRBD vs. Mayastor NVMe/TCP resource/latency tradeoffs | Head-to-head 25/100 GbE `fio` benchmarks of DRBD 9.3.5 TCP/RDMA2 vs. Mayastor 2.12.2 on Gen5 NVMe |
| `kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026` | Kubernetes Scheduling & DRA | `databases-authz-infra` | `r2` (new) | `2026-12-24` | `2027-06-24` | `k8s-137-podgroup-dra-claims-and-kueue-for-fleet-gpu-starter`, `kubernetes-136-dra-prioritized-lists-partitionable-gpus-and-device-taints-2026`, `kueue-karpenter-capacitybuffers-and-psi-contention-2026` | `Refs #20785` | K8s v1.37 promotes `Workload`/`PodGroup` (`v1beta1`, KEP-4671) and `DRAWorkloadResourceClaims` (KEP-5729) to Beta: native `PodGroup` queueing, mutable `minCount`, `disruptionMode: all/single`, shared group `ResourceClaim` beyond 256 Pods, and clean handoff with Kueue | Per-replica unique GPU-NIC claims and topology-aware `PodGroup` placement (KEP-5732) |
| `talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh` | Immutable OS & PQ PKI | `databases-authz-infra` | `r2` (refresh) | `2026-12-24` | `2027-06-24` | `talos-115-p384-ml-dsa-rotation-and-cis-v2-audit-for-homelab-starter`, `talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026`, `sidero-omni-114-to-1151-fips-etcd-ca-rotation-host-pools-and-siderolink-psk-2026` | `Refs #20785` | Talos 1.15 adds P-384 CAs (CNSA 1.0), opt-in ML-DSA (`--with-pqc`, FIPS CMVP #5247 covers ML-KEM only), SideroLink PSK, and CIS Benchmark v2.0.0 (NIST 800-53 Rev. 5, Trusted Boot PCR 7, `KmsgLogConfig`); Aggregator CA still unrotated by `rotate-ca` | Automated Aggregator CA rotation and Kubernetes/etcd ML-DSA timeline |
| `drbd-935-quorum-witness-and-numa-tuning-for-talos-homelab-starter` | Homelab Storage | `databases-authz-infra` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `drbd-935-linstor-quorum-split-brain-and-nvme-tcp-benchmarks-2026`, `piraeus-211-nri-volume-qos-and-drbd-935-on-talos-115-homelab-starter` | `Refs #20785` | Single-Primary quorum default, NUMA co-location audit, and `WFBitMapS`/`FIN-WAIT-1` watchdogs | Live Threadripper NUMA topology capture |
| `k8s-137-podgroup-dra-claims-and-kueue-for-fleet-gpu-starter` | K8s GPU Scheduling | `databases-authz-infra` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `kubernetes-dra-podgroup-workload-claims-and-kueue-gang-scheduling-2026`, `kubernetes-136-dra-partitionable-gpus-and-device-taints-on-talos-starter` | `Refs #20785` | `v1beta1` `disruptionMode` migration, shared vs. per-Pod DRA claims, and Kueue admission split | Kueue `v0.16+` native `PodGroup` controller parity |
| `talos-115-p384-ml-dsa-rotation-and-cis-v2-audit-for-homelab-starter` | Talos PKI & Compliance | `databases-authz-infra` | `r1` (starter) | `2026-12-24` | `2027-03-24` | `talos-linux-115-post-quantum-ca-p384-ml-dsa-and-cis-v2-2026-refresh`, `omni-115-host-pools-etcd-ca-rotation-and-siderolink-psk-starter` | `Refs #20785` | P-384 rotation runbook, `1.15+` ML-DSA gate, and `talosctl get securitystate` + `KmsgLogConfig` audit | Out-of-band Aggregator CA rotation script |

## Newly Queued for Lane 4 (`lane4-b063+`)

- `kubernetes-kep-5732-topology-aware-workload-scheduling-and-compositepodgroup-2026`
- `openfga-v2-weighted-graph-check-vs-spicedb-distributed-query-planner-2026`
- `comfyui-k8s-dra-partitionable-gpu-autoscaling-on-talos-2026`
- `drbd-mainline-linux-72-in-tree-vs-dkms-packaging-on-talos-and-xcp-ng-2026`
