# Rook-Ceph `v1.20`–`v1.21.5` (Dec 2026): Mandatory `msgr2`, RBD QoS via `VolumeAttributesClass`, Automated OSD Replacement, Security Hardening, and Talos Linux Operations (2026)

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r2` (Deep Dive)
- **Starter Draft**: [rook-ceph-1215-vs-longhorn-mayastor-and-linstor-on-talos-homelab-starter.md](./rook-ceph-1215-vs-longhorn-mayastor-and-linstor-on-talos-homelab-starter.md)
- **Related Program**: Research Library (`#20785`), Talos Linux homelab & `fleet` stateful storage
- **Last Verified**: 2026-12-23

## 1. Executive Summary

**Rook** (`rook/rook`, CNCF Graduated) is the standard Kubernetes operator for **Ceph**, providing unified distributed block (RBD), POSIX shared filesystem (CephFS), S3/Swift object (RGW), NFS, and NVMe-oF storage. Across **`v1.20.9`–`v1.20.11`** and **`v1.21.0`–`v1.21.5`** (October–December 18, 2026), Rook introduced breaking protocol-security defaults (**`msgr2` required by default**, requiring Linux kernel 5.11+), support for **Ceph Umbrella (`v21` / `v21.2.1`)**, **RBD QoS** enforced via Kubernetes `VolumeAttributesClass` + cgroup v2 `io.max`, **automated CRUSH-preserving OSD replacement**, **NVMe-oF SPDK interrupt mode**, and an intensive wave of credential-redaction and GHSA security fixes ([rook/rook Releases](https://github.com/rook/rook/releases)).

For Drew's Talos Linux homelab cluster and `fleet` stateful workloads, Rook-Ceph is the unified-storage counterpart to [Longhorn `v1.8`–`v1.13`](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md), [OpenEBS Mayastor SPDK](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md), and [LINSTOR/DRBD](../software-tools/xostor-vs-ceph-vs-linstor-homelab-clusters.md).

## 2. Release Progression (`v1.21.0` → `v1.21.5`, Oct–Dec 2026)

All items below are verified directly from the upstream release notes ([rook/rook Releases](https://github.com/rook/rook/releases)):

| Release | Date | Key Features, Breaking Changes & Security Fixes |
| :--- | :--- | :--- |
| **`v1.21.0`** | 2026-10-06 | **Breaking**: Helm OCI chart tags drop the `v` prefix (`1.21.0` vs `v1.21.0`); **`msgr2` required by default** (kernel 5.11+, opt-out via `network.connections.requireMsgr2: false`); NFS installs must explicitly define a `.nfs` `CephBlockPool`. **Features**: Ceph Umbrella (`v21`) support; **RBD QoS** via `VolumeAttributesClass` using `krbd` + cgroup v2 `io.max`; **automated OSD replacement** (drains/destroys annotated host-based OSD while preserving its CRUSH position; PVC-based OSDs unsupported); automatic toolbox keyring/`ceph.conf` reload; `spec.dashboard.sslCertificateRef` TLS Secret reconciliation; `rook-csi-operator-image-set-configmap` emptied so `ceph-csi-operator` manages default CSI images. |
| **`v1.21.1`** | 2026-10-26 | Enforced secure `msgr2` mode for mon connections (`#18324`); disabled insecure global ID reclaim (`#18597`); **enabled SPDK interrupt mode on NVMe-oF gateway** to cut idle CPU (`#18599`); skipped `nbd`, `drbd`, and `zram` devices in OSD device discovery (`#18490` — critical when co-locating or migrating from DRBD/LINSTOR). |
| **`v1.21.2`** | 2026-11-05 | Disabled `msgr1` on OSD, MGR, and MDS when `msgr2` is required (`#18557`); refused OBC relink of buckets owned by another user (`#18660`); broad log/error secret redaction (`#18665`, `#18669`, `#18670`, `#18671`, `#18661`). |
| **`v1.21.3`** | 2026-11-24 | Fixed **`GHSA-3677-89f9-8p44`**; optional restriction of parallel OSD updates to one failure domain (`#18822`); stopped interpolating RGW account purge args into shell (`#18709`); rejected line breaks in `assimilate-conf` (`#18723`); never take probe handlers from CRs (`#18713`); constrained additional volume mounts inside root directory (`#18714`). |
| **`v1.21.4`** | 2026-12-09 | Fixed 4 advisories (**`GHSA-85f3-g2pw-w88j`**, **`GHSA-7q6w-64v8-h6wf`**, **`GHSA-qjqw-24x5-426q`**, **`GHSA-693r-hvj7-j627`**); kept OSD/lockbox keyrings owner-readable only (`#18925`); limited crash-collector MGR caps (`#18939`); redacted query-string auth in ops-log sidecar (`#18948`) and `ceph-volume` output (`#18785`); carried `msgr2` port in dual-stack/floating mon bind addresses (`#19004`). |
| **`v1.21.5`** | 2026-12-18 | Fixed **`GHSA-9955-2rcm-hw79`** (`ceph-volume` logs written to private directory `#19016`) and **`GHSA-j2pg-5qw9-w5c6`** (reconcile bucket notifications only on a claim's own bucket `#19027`); bumped **`ceph-csi-operator` to `v1.1.1`** and **`cephcsi` to `v3.18.2`** (`#19089`); supported Ceph `v21.2.1` MGR standby statuses (`#19075`). |

## 3. Running Rook-Ceph on Talos Linux: Operational Reality

Official Sidero Labs documentation ([Talos Ceph with Rook Guide](https://docs.siderolabs.com/kubernetes-guides/csi/ceph-with-rook)) and 2026 Talos deployment guides ([OneUptime Rook-Ceph on Talos](https://oneuptime.com/blog/post/2026-03-03-set-up-rook-ceph-storage-cluster-on-talos-linux/view)) establish clear operational requirements and gotchas:

1. **No Special Talos System Extension Needed for Basic Host-Storage Clusters**: Unlike DRBD/LINSTOR or custom kernel modules, Rook-Ceph runs on stock Talos Linux once the `rook-ceph` namespace is labeled `pod-security.kubernetes.io/enforce=privileged` and each worker node has at least one raw, unpartitioned dedicated disk (since Talos reserves its entire OS disk) plus >= 4 GB RAM headroom per OSD node.
2. **Minimum 3 Non-Control-Plane Nodes & Helm Field-Ownership Trap**: Rook defaults to 3 MONs on non-control-plane nodes. On a 2-worker cluster, cluster creation stalls with `cannot start 3 mons on 2 node(s) when allowMultiplePerNode is false`. Attempting to fix this via `helm upgrade --set cephClusterSpec.mon.allowMultiplePerNode=true` fails with a server-side field-ownership conflict because the Rook operator already owns `CephCluster` spec fields; operators must `kubectl patch` directly (introducing Helm value drift) ([Talos Ceph with Rook Guide](https://docs.siderolabs.com/kubernetes-guides/csi/ceph-with-rook)).
3. **Kubernetes Version Matrix & Upgrade Discipline**: Rook `v1.20.x` supports Kubernetes `v1.31`–`v1.36` ([Talos Ceph with Rook Guide](https://docs.siderolabs.com/kubernetes-guides/csi/ceph-with-rook)). During Talos node upgrades, always gate on `HEALTH_OK` and upgrade strictly one node at a time, waiting for `HEALTH_OK` between reboots.
4. **Co-Existence with DRBD**: Rook `v1.21.1` / `v1.20.9` explicitly skips `nbd`, `drbd`, and `zram` devices during OSD auto-discovery (`#18490`), preventing accidental OSD formatting of active LINSTOR/DRBD volumes on mixed-storage nodes.

## 4. Trade-Offs vs. Longhorn, Mayastor & LINSTOR on a Threadripper Homelab

- **Why Rook-Ceph Wins**: Single operator delivers RBD block, CephFS `ReadWriteMany` POSIX filesystems, and S3-compatible RGW object storage (useful for local backup/artifact/ComfyUI model buckets without deploying a separate MinIO/Garage cluster), plus native `VolumeAttributesClass` RBD QoS and CRUSH-preserving OSD replacement in `v1.21`.
- **Where Rook-Ceph Hurts**: Higher RAM/CPU baseline and operational complexity than [LINSTOR/DRBD](../software-tools/xostor-vs-ceph-vs-linstor-homelab-clusters.md) or [Longhorn `v1.13`](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md) on small 3-node homelab clusters, and noticeably higher single-thread NVMe latency than raw local NVMe or tuned SPDK unless backed by fast 10/25GbE+ networking.

## 5. Cross-References

- Starter draft: [rook-ceph-1215-vs-longhorn-mayastor-and-linstor-on-talos-homelab-starter.md](./rook-ceph-1215-vs-longhorn-mayastor-and-linstor-on-talos-homelab-starter.md)
- Related Kubernetes/Talos storage studies:
  - [Longhorn `v1.8`–`v1.13` SPDK v2 & Talos Linux](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md)
  - [OpenEBS Mayastor SPDK on Talos vs. LINSTOR/DRBD](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md)
  - [XOSTOR vs. Ceph vs. LINSTOR Homelab Clusters](../software-tools/xostor-vs-ceph-vs-linstor-homelab-clusters.md)
  - [Kubernetes `1.35` Timbernetes & Talos](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md)
