# Cozystack (`v0.31`–`v1.6.0`, 2025–2026): CNCF Sandbox Bare-Metal Private Cloud Uniting Talos Linux, KubeVirt, LINSTOR, Kube-OVN, and `cozypkg`

- **Tier**: `r2` (Deep Dive)
- **Lane**: `databases-authz-infra` (Lane 4, Batch 051)
- **Date**: `2026-12-23`
- **Tracking**: `Refs #20785`
- **Related Starter (`r1`)**: [Cozystack v1.6.0 Talos + KubeVirt + LINSTOR Bare-Metal Private Cloud Evaluation](./starter-cozystack-v160-talos-kubevirt-linstor-bare-metal-private-cloud-evaluation-2026.md)
- **Related Catalog Entries**:
  - [KubeVirt v1.5–v1.10.0 on Talos & LINSTOR Live Migration](./kubevirt-v15-to-v110-2025-2026-multi-hypervisor-hal-tdx-cbt-c-monitor-and-talos-linstor-live-migration-2026.md)
  - [CloudNativePG 1.28–1.30 on Talos & LINSTOR](./cloudnativepg-128-to-130-2025-2026-lease-failover-image-catalog-extensions-databaserole-crd-and-cve-2026-44477-2026.md)
  - [IncusOS with LINSTOR vs. Talos Linux and XCP-ng for Threadripper Homelab](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md)
  - [Cilium 1.20 Gateway API and Tetragon 1.8 on Talos Homelab](./cilium-120-gateway-api-and-tetragon-18-on-talos-homelab.md)

## Executive Summary

**Cozystack** (Apache 2.0, accepted as a **CNCF Sandbox project in March 2025**) is an open-source Kubernetes-native PaaS/IaaS platform that turns bare-metal servers into a multi-tenant private cloud offering managed Kubernetes clusters, KVM virtual machines, managed databases, and GPU workloads — all reconciled declaratively through the Kubernetes API ([Cozystack v0.31–0.33 Blog](https://cozystack.io/blog/2025/07/cozystack-v0-31-0-33/); [Cozystack: Turning Bare Metal Into Your Own Cloud — Aug 10, 2026](https://daminibansal.medium.com/cozystack-turning-bare-metal-into-your-own-cloud-969027485757)). Rather than inventing proprietary hypervisors or storage engines, Cozystack integrates the exact open-source stack we track in Lane 4 — **Talos Linux, KubeVirt, LINSTOR/DRBD, Kube-OVN / Cilium, CloudNativePG, MetalLB, FluxCD, Velero, and VictoriaMetrics** — and matured from `v0.31` (July 2025) through `v1.0`–`v1.5` (mid-2026) to **`v1.6.0`** (late 2026) ([Cozystack Blog](https://cozystack.io/blog/)).

## Release Progression (`v0.31` → `v1.6.0`)

| Release Line        | Window           | Architectural Milestones                                                                                                                                                                                                                                                  |
| :------------------ | :--------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`v0.31`–`v0.33`** | Jul `2025`       | Replaced Helm with **`cozypkg`** package manager; Velero S3 backups & optional NFS module; air-gapped Talos Linux install guide; GPU support for tenant K8s clusters; multi-arch **ARM64** builds; VPA expansion; formal Alpha/Beta/RC + `release-X.Y` backport lifecycle |
| **`v1.0`–`v1.5`**   | Early–Mid `2026` | Package-based flavor selection (`cozypkg` networking flavors: Cilium, Kube-OVN, or no-op for existing clusters); GPU passthrough; managed database TLS; built-in backups; growing CNCF `ADOPTERS.md`                                                                      |
| **`v1.6.0`**        | Late `2026`      | **Moves tenant Kubernetes workers onto Talos Linux**; **tenant-controlled OIDC**; **`SecurityGroup` firewall API**; **hierarchical quotas**                                                                                                                               |

_Sources: [Cozystack Blog](https://cozystack.io/blog/), [Cozystack v0.31–0.33](https://cozystack.io/blog/2025/07/cozystack-v0-31-0-33/), [Medium Cozystack Overview (Aug 10, 2026)](https://daminibansal.medium.com/cozystack-turning-bare-metal-into-your-own-cloud-969027485757)._

## Architectural Design & Trade-Offs

1. **Everything Is a Kubernetes Object + `cozypkg` Modularity**:
   - Ordering a managed PostgreSQL cluster (via CloudNativePG), a KubeVirt VM, or a tenant Talos Kubernetes cluster uses the exact same `kubectl`/Flux GitOps workflow.
   - Replacing raw Helm charts with `cozypkg` lets operators pick modular infrastructure flavors (e.g., Kube-OVN for IP-preserving KubeVirt live migration alongside Cilium/MetalLB) without maintaining bespoke glue charts.
2. **True Multi-Tenancy (`v1.6.0`)**:
   - Moving tenant worker nodes to **Talos Linux**, adding **tenant-controlled OIDC**, a **`SecurityGroup` firewall API**, and **hierarchical quotas** makes Cozystack viable not just for homelabs, but for isolating `fleet`/`launchpad` staging vs. production tenants on shared bare metal.
3. **Operational Trade-Offs vs. Bespoke Talos or IncusOS**:
   - **Pro**: Eliminates the months of integration toil required to wire Talos + KubeVirt + LINSTOR/DRBD + Kube-OVN + CloudNativePG + FluxCD + monitoring by hand (and provides tested version matrices on `release-X.Y` branches).
   - **Con**: Adds an opinionated platform layer (`cozypkg`, Flux operators, nested tenant control planes) — heavier than a single-node or small 3-node bespoke Talos cluster or [IncusOS + LINSTOR](./incusos-with-linstor-vs-talos-linux-and-xcp-ng-for-threadripper-homelab-2026.md) if you do not need multi-tenant K8s-as-a-Service.

## Concrete Relevance to `fleet` & Homelab Threadripper Cluster

- **Reference Integration Blueprint**: Even if you run a leaner bespoke Talos cluster on homelab hardware, Cozystack's pinned version matrices (Talos + KubeVirt + LINSTOR + Kube-OVN + Cilium + CloudNativePG) are a live, CNCF-tested reference for which component versions interoperate cleanly.
- **Adopt Directly When Multi-Tenancy Matters**: If `fleet` expands to host isolated tenant Kubernetes clusters + GPU VMs + managed Postgres on bare metal, Cozystack `v1.6.0` gives you Talos tenant workers, `SecurityGroup` APIs, and hierarchical quotas out of the box.

## Primary Sources

- [Cozystack Official Blog (`v1.6.0` Release Summary)](https://cozystack.io/blog/)
- [Cozystack `v0.31`–`0.33` Release Notes (`cozypkg`, Air-Gap Talos, ARM64, Lifecycle — Jul 9, 2025)](https://cozystack.io/blog/2025/07/cozystack-v0-31-0-33/)
- [Cozystack: Turning Bare Metal Into Your Own Cloud (Aug 10, 2026)](https://daminibansal.medium.com/cozystack-turning-bare-metal-into-your-own-cloud-969027485757)
