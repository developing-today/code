# Starter: Cozystack `v1.6.0` Talos + KubeVirt + LINSTOR Bare-Metal Private Cloud Evaluation (`2026`)

- **Tier**: `r1` (Starter / Runbook Seed)
- **Lane**: `databases-authz-infra` (Lane 4, Batch 051)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Deep Dive (`r2`)**: [Cozystack (`v0.31`–`v1.6.0`) Deep Dive](./cozystack-v031-to-v160-2025-2026-cncf-sandbox-bare-metal-cloud-cozypkg-talos-tenant-workers-kubevirt-and-linstor-2026.md)

## Evaluation Checklist

1. **Decide single-cluster vs. multi-tenant PaaS**: If you only run one homelab cluster, a lean bespoke Talos or [IncusOS + LINSTOR](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md) setup is simpler; choose **Cozystack `v1.6.0+`** when you want multi-tenant Talos worker clusters, `SecurityGroup` firewalls, hierarchical quotas, and self-service KubeVirt/CloudNativePG via one K8s API.
2. **Pick `cozypkg` networking flavor**: Use **Kube-OVN** if you need seamless IP-preserving [KubeVirt live migration](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md), or Cilium/no-op where appropriate.
3. **Track `release-X.Y` branches**: Pin to a Cozystack minor release branch and use its tested Talos/LINSTOR/KubeVirt/CloudNativePG component matrix for predictable upgrades.
