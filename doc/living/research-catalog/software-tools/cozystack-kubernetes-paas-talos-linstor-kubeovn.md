# Cozystack 1.8 (Canonical Name vs. "Comfy Stack"): Kubernetes PaaS on Talos, LINSTOR & `cozyplane`

- **Status**: `r2` (Deep Research)
- **Lane**: Lane 4 — Databases, AuthZ & Infra (`research-library-lane4-b015-v1`)
- **Last Verified**: 2026-12-21
- **Tracking**: Refs #20785

## Naming Verification

The canonical open-source Kubernetes PaaS project is **Cozystack** ([cozystack.io](https://cozystack.io/docs/guides/platform-stack/), a **CNCF** project licensed under **Apache 2.0**)—not "Comfy stack" (which is an informal conflation with ComfyUI, an unrelated node-based AI image/video workflow tool).

## Verified Architecture & Cozystack 1.8 (December 2026) Breakthroughs

Cozystack turns bare-metal servers into a multi-tenant cloud platform providing managed Kubernetes-as-a-Service, KubeVirt VMs, and managed stateful applications (PostgreSQL, ClickHouse, Kafka, NATS, FoundationDB, OpenBAO, SeaweedFS, Qdrant, Valkey/Redis, Harbor) through a single Kubernetes API ([Cozystack Platform Stack](https://cozystack.io/docs/guides/platform-stack/), [Cozystack 1.8 Release Blog](https://cozystack.io/blog/2026/12/cozystack-1-8-etcd-cozyplane-vpc-credentials-observability/)).

### 1. Core Stack Layers

- **OS Layer**: **Talos Linux** (MPL-2.0 immutable API-driven OS with no SSH, shell, or mutable rootfs). Cozystack 1.8 ships **Talos 1.14.4** on platform nodes and **Talos 1.13.12** on tenant workers, patching a kernel vulnerability that allowed a KubeVirt guest escape to the host ([Cozystack 1.8 Release Blog](https://cozystack.io/blog/2026/12/cozystack-1-8-etcd-cozyplane-vpc-credentials-observability/)).
- **Tenant Control Planes**: Uses **Kamaji** ([Kamaji Hosted Control Planes (Starter Draft)](../software-tools/kamaji-hosted-kubernetes-control-planes.md)) to run tenant Kubernetes control planes as pods. Starting in **Cozystack 1.8** (Dec 15, 2026), **every new tenant cluster gets its own dedicated `EtcdCluster`** (`kubernetes-<name>-etcd`) and Kamaji `DataStore`, eliminating shared-etcd noisy-neighbor blast radius and simplifying per-cluster CA/etcd backup and restore.
- **Networking (`cozyplane` vs. Kube-OVN)**: Historically built on **Kube-OVN** + Cilium ([Kube-OVN CNI (Starter Draft)](../software-tools/kube-ovn-cni-kubernetes-vpc-multitenancy.md)), Cozystack 1.8 introduces **`cozyplane`**—an eBPF-based CNI with an aggregated API server (`sdn.cozystack.io`) and socket-level `kube-proxy` replacement that **replaces Kube-OVN, Cilium, and `kube-proxy` simultaneously** while delivering real isolated tenant **VPCs** for both Kubernetes clusters and KubeVirt VMs.
- **Storage (`LINSTOR/DRBD` & Experimental `Blockstor`)**: Replicates block storage via **LINSTOR/DRBD** (and SeaweedFS for S3 object storage). Cozystack 1.8 adds **`Blockstor`**, an experimental LINSTOR-API-compatible storage control plane (`storage.backend: blockstor`) with a staged migration path (`hold` → `adopt`) off LINSTOR.

### 2. Security & Operations Hardening in v1.8

- **Dynamic Credentials API**: PostgreSQL passwords are now issued and revoked dynamically via Cozystack's Credentials API rather than stored in static `<release>-credentials` Secrets.
- **Log-Routing Isolation**: Fluent Bit nests parsed application JSON under `log_processed` so a tenant container cannot forge log fields used for routing or tenant isolation.
- **Upgrade Constraints**: Cozystack 1.8 enforces **Kafka KRaft-only** (auto-migrating 3.8/3.9 → 4.3 and blocking ZooKeeper clusters), requires Kubernetes 1.33+ for its one-way Cluster API upgrade, performs irreversible LINSTOR/Keycloak DB migrations, and strictly spreads system replicas across nodes (single-node test labs must set `scheduling.globalAppTopologySpreadConstraints: ScheduleAnyway`).

## Relevance to Self-Hosted Cloud, `Fleet` & Homelab

- **Full-Stack Private Cloud Reference**: Cozystack 1.8 directly unifies almost every infrastructure component in Lane 4—Talos, LINSTOR/DRBD, KubeVirt, Kamaji, OpenBAO, NATS, and PostgreSQL—into a declarative bare-metal PaaS blueprint.

## Related Catalog Entries

- [XCP-ng, Xen Orchestra & XOSTOR (LINSTOR/DRBD)](../software-tools/xcpng-xen-orchestra-xostor-linstor-drbd.md)
- [Kube-OVN CNI & Kubernetes VPC Multi-Tenancy (Starter Draft)](../software-tools/kube-ovn-cni-kubernetes-vpc-multitenancy.md)
- [Kamaji Hosted Kubernetes Control Planes (Starter Draft)](../software-tools/kamaji-hosted-kubernetes-control-planes.md)
- [Declarative Cloudflare + Turso Deployment](../crosscutting/declarative-cf-turso-deploy.md)

## Sources

- [Cozystack Documentation — Platform Stack](https://cozystack.io/docs/guides/platform-stack/)
- [Cozystack Blog — Cozystack 1.8: Dedicated etcd, cozyplane VPCs, Blockstor & Credentials API (Dec 15, 2026)](https://cozystack.io/blog/2026/12/cozystack-1-8-etcd-cozyplane-vpc-credentials-observability/)
