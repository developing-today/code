# Rook-Ceph `v1.21.5` vs. Longhorn, Mayastor & LINSTOR on Talos Homelab — Starter Draft

- **Lane**: Lane 4 — Databases, AuthZ & Infra (`databases-authz-infra`)
- **Stage**: `r1` (Starter Draft)
- **Deep Dive**: [rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md](./rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md)
- **Related Program**: Research Library (`#20785`)

## Scope

Quick orientation for evaluating **Rook-Ceph `v1.21.5`** (Dec 18, 2026) as a unified block (RBD) + shared filesystem (CephFS) + S3 object (RGW) storage layer on Talos Linux alongside [Longhorn `v1.13`](./longhorn-v18-to-v113-spdk-v2-data-engine-interrupt-mode-and-talos-linux-2026.md) and [OpenEBS Mayastor](./openebs-mayastor-spdk-nvme-of-on-talos-linux-cfs-throttling-vs-linstor-drbd-2026.md).

## Key Takeaways

- **Headline `v1.21` Upgrades**: Mandatory `msgr2` (kernel 5.11+), Ceph Umbrella (`v21`/`v21.2.1`), RBD QoS via `VolumeAttributesClass` + cgroup v2 `io.max`, automated CRUSH-preserving OSD replacement, NVMe-oF SPDK interrupt mode, `ceph-csi-operator v1.1.1` / `cephcsi v3.18.2`, and 7 GHSA security fixes across `v1.21.3`–`v1.21.5` ([rook/rook Releases](https://github.com/rook/rook/releases)).
- **Talos Fit**: Runs without a custom Talos system extension (just privileged Pod Security on `rook-ceph` + dedicated raw disks on 3+ workers), and `v1.21.1+` skips `drbd`/`nbd`/`zram` during OSD discovery ([Talos Ceph with Rook Guide](https://docs.siderolabs.com/kubernetes-guides/csi/ceph-with-rook)).
- **Next Step**: Read [rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md](./rook-ceph-120-to-1215-msgr2-rbd-qos-automated-osd-replacement-and-talos-2026.md) for the full release security log, Helm field-ownership gotcha, and upgrade discipline.
