# Starter Draft: XCP-ng `8.3` LTS vs. Talos/KubeVirt & IncusOS+LINSTOR for Threadripper Homelab

- **Category**: `databases-authz-infra`
- **Lane**: `research-library-lane4` (`lane4-b052`)
- **Status**: `r1` (Starter Draft — Cross-Linked)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-06-23`
- **Tracking**: `Refs #20785`
- **Parent Research**: [XCP-ng `8.3` LTS & XOSTOR Refresh](./xcp-ng-83-lts-and-xostor-2025-2026-refresh-xo-lite-4kn-largeblock-drbd-panic-caveats-and-talos-incusos-comparison-2026.md)

## Decision Matrix for Threadripper Homelab

- **Avoid XOSTOR on XCP-ng `8.3` LTS** for primary hyperconverged NVMe workloads given 2026 DRBD bitmap-shrink kernel panics (`#12309`) and May 2026 update regressions.
- **If choosing XCP-ng `8.3` LTS**: Pair with external/local ZFS (`2.1.15`) or NFS/iSCSI storage (avoiding `largeblock` 512B emulation overhead on 4Kn NVMe where possible) and account for the IPv6 port-80 `https-only` caveat.
- **Recommended Default for `fleet` + K8s**: Stay on [Talos Linux + KubeVirt + LINSTOR](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md) (or [IncusOS + LINSTOR](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)) for modern `6.x` kernels, clean DRBD 9 support, and declarative GitOps/Nix workflows.
