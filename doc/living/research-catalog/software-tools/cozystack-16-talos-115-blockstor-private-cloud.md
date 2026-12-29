---
slug: cozystack-16-talos-115-blockstor-private-cloud
title: "Cozystack v1.6, Talos Linux 1.14/1.15, and Blockstor: Kubernetes-Native Private Cloud Stack"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - blockstor-go-linstor-drbd.md
  - talos-hypervisor-omni-115.md
  - xcpng-83-lts-xostor-linstor-xo6-2026.md
  - cockroachdb-26-cspann-distributed-sql-rls.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# Cozystack v1.6, Talos Linux 1.14/1.15, and Blockstor: Kubernetes-Native Private Cloud Stack

## Naming Clarification ("Comfy stack" vs. Cozystack)

Requests occasionally refer to "Comfy stack" alongside Kubernetes, Talos Linux, and LINSTOR/DRBD. The canonical infrastructure project is **Cozystack** (`cozystack.io`, maintained by Ænix)—an open-source, Kubernetes-native private cloud / PaaS platform. It is unrelated to **ComfyUI** (the node-based generative AI image/video workflow tool).

## Summary

In 2026, **Cozystack** (`v1.5`–`v1.6.0`, August 4, 2026) matured into a cohesive bare-metal private cloud built on **Talos Linux**, **Flux CD**, **Kamaji**, **Cluster API**, **KubeVirt**, **Cilium + Kube-OVN**, and **DRBD/LINSTOR**—and its maintainers open-sourced **Blockstor**, a Go rewrite of a LINSTOR-compatible storage control plane. In parallel, **Talos Linux 1.14** (September 3, 2026) and **Talos Omni 1.15** (December 17, 2026, pairing with Talos 1.15) introduced native VM visibility/control for **Talos Hypervisor**, config-contract migration with pre-apply validation locks, and rolling etcd CA rotation.

## Architecture & Evolution

- **Immutable Host Layer (Talos Linux)**: Talos Linux eliminates SSH, shells, and mutable package managers, configuring hosts exclusively via a declarative gRPC API. Cozystack builds custom Talos system images bundling ZFS, DRBD, and OpenvSwitch kernel modules so minor OS upgrades rarely require VM eviction or storage rebuilds.
- **Tenant Kubernetes & VM Convergence (Cozystack v1.5–v1.6.0)**:
  - **Talos Tenant Workers (`v1.6.0`)**: Tenant Kubernetes worker nodes moved from Ubuntu/`kubeadm` to **Talos Linux** via Cluster API Bootstrap Provider Talos, booting from a CDI-delivered Talos image onto a single Talos-managed disk with automatic `MachineHealthCheck` remediation (`maxUnhealthy: 50%`).
  - **Simplified VM Primitives**: Cozystack collapses KubeVirt's `VirtualMachine`, `DataVolume`, and `PVC` machinery into two primitives—**VM Disk** and **VM Instance**—supporting golden images, fast cloning, GPU passthrough, and HAMi fractional GPU sharing (`v1.4`–`v1.5`).
  - **Multi-Tenant Security & Quotas (`v1.6.0`)**: Adds tenant-controlled OIDC (`System` Keycloak / `CustomConfig` / `None`) for Kubernetes & Grafana, a namespace-scoped `SecurityGroup` (`sdn.cozystack.io/v1alpha1`) API compiling to `CiliumNetworkPolicy`, hierarchical subtree `ResourceQuota` enforcement (preventing child-tenant quota overcommitment), and `cozystack-operator` `LimitRange` memory guardrails for system namespaces.
  - **Networking**: Uses **Kube-OVN** (Open Virtual Network) for per-namespace subnets, IP/MAC persistence across KubeVirt live migrations, and Multus attachments, paired with **Cilium** (including opt-in Gateway API ingress in `v1.5`) and MetalLB/FRR.
- **Storage Layer (Piraeus/LINSTOR + Blockstor)**: Uses synchronous DRBD block replication orchestrated by LINSTOR/Piraeus, plus the newly open-sourced **[Blockstor](blockstor-go-linstor-drbd.md)**—a Go-native LINSTOR-compatible storage system supporting LVM, ZFS, and DRBD while preserving the LINSTOR REST API for existing tooling.
- **Talos & Omni Late-2026 Evolution**: Sidero Labs joined Yardi (September 14, 2026), shipped CIS Talos Linux Benchmark v2.0.0 (October 19, 2026), and released **Omni 1.15** (December 17, 2026) with FIPS 140-3 builds, expanded credential/session audit logging (`kubeconfig`/`talosconfig` requests, `kubectl exec`/`attach`/`port-forward`), rolling etcd CA rotation, and the initial UI/API for **[Talos Hypervisor](talos-hypervisor-omni-115.md)**.

## Design Trade-Offs & Failure Modes

- **Upgrade Blast Radius on v1.6 Migration**: Upgrading existing Cozystack clusters to `v1.6.0` triggers a full rolling replacement of tenant worker nodes from Ubuntu to Talos Linux, reprovisioning worker disks and re-pulling container images. Operators can temporarily set `MachineHealthCheck` `maxUnhealthy: 0%` during transition to prevent runaway replacements.
- **SecurityGroup Semantics (Additive Only in v1.6)**: `SecurityGroup` rules in `v1.6.0` are currently additive (allow-list rules); an empty rule list does **not** enforce default-deny because effective connectivity is computed across all matching policies. Fail-closed isolation still requires explicit default-deny network policies until Cozystack's planned default-deny mode lands.
- **System Namespace LimitRange Safety Holds**: If a system DaemonSet/Pod requests more memory than `cozystack-system-defaults`, admission rejects pod creation; `cozystack-operator` mitigates this by withdrawing the `LimitRange` and placing an operator-acknowledged safety hold on the namespace.
- **Operational Complexity vs. Traditional Hypervisors**: Running Talos + Flux + Kamaji + Kube-OVN + Cilium + KubeVirt + LINSTOR/DRBD yields a unified Kubernetes API for VMs, tenant K8s, and managed databases, but has a steeper debugging surface than a traditional hypervisor pool like [XCP-ng 8.3 LTS + XOSTOR](xcpng-83-lts-xostor-linstor-xo6-2026.md) when networking or storage breaks at L2/L3.

## Cross-Platform, Wasm & Android Implications

- Bare-metal and VM infrastructure runs on Linux (`x86_64`/`arm64`). Talos's API-only model and Cozystack's declarative CRDs fit cleanly into Nix/GitOps pipelines (`talosctl`, `omnictl`, Flux), while KubeVirt VMs can host Android CI emulators (KVM-accelerated) or Wasm/Linux build runners inside isolated tenant namespaces.

## Concrete Relevance to `developing-today/code`

- **Homelab Threadripper Cluster & `fleet`**: Cozystack on Talos Linux is a direct candidate for running `fleet` nodes, Nix builders, isolated KubeVirt VMs, and managed Postgres/ClickHouse on bare metal with declarative GitOps and DRBD block replication—without adopting OpenStack's operational weight.
- **Security & Multi-Tenancy**: Hierarchical subtree quotas, tenant-scoped OIDC, and Omni 1.15's credential/exec audit trail align well with [Fail-Closed Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md) and zero-SSH host hardening.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Cozystack `v1.5`/`v1.6.0` features, `cozystack-operator` memory LimitRange behavior (Oct 30, 2026 docs), Blockstor announcement, Talos `1.14.0` (Sep 3, 2026), and Omni `1.15` (Dec 17, 2026) features are documented in official Cozystack and Sidero Labs sources.
- **Vendor Claims**: Cozystack's positioning vs. OpenStack and "deploy in minutes" claims reflect Ænix's marketing/blog framing; real bare-metal bring-up still depends on switch VLAN/BGP, IPMI/PXE, and disk layout hygiene.
- **Open / Speculative**: Production maturity of Blockstor vs. upstream Java-based LINSTOR controller under split-brain and large-cluster resync conditions (tracked in [Blockstor starter draft](blockstor-go-linstor-drbd.md)).

## Primary Citations

- [Cozystack 1.6 Release Blog](https://cozystack.io/blog/2026/08/cozystack-1-6-talos-workers-tenant-sso-security-groups-hierarchical-quotas/)
- [Cozystack Platform Overview & Blockstor Announcement](https://cozystack.io/topics/platform/)
- [Cozystack System Component Memory Limits](https://cozystack.io/docs/operations/configuration/system-memory-limits/)
- [Talos Linux Support Matrix (v1.14)](https://docs.siderolabs.com/talos/v1.14/getting-started/support-matrix)
- [New in Talos Omni 1.15](https://www.siderolabs.com/blog/new-in-talos-omni-1-15)
- [DIY: Create Your Own Cloud with Kubernetes (Part 1 & Part 2)](https://kubernetes.io/blog/2024/04/05/diy-create-your-own-cloud-with-kubernetes-part-2/)
