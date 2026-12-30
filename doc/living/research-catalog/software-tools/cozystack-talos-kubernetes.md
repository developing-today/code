# Cozystack, Talos Linux & Immutable Kubernetes PaaS (2026)

- **Status:** `r2` (Promoted Deep Dive)
- **Category:** `software-tool`
- **Lane:** `lane-4` (`databases-authz-infra`)
- **Tracking Issue(s):** `#1817`, `#1086`, `#1087`, `#1088`, `#1090`, `#1810`, `#20785`
- **Related Entries:** [`drbd-linbit-linstor.md`](drbd-linbit-linstor.md), [`xcp-ng.md`](xcp-ng.md), [`cockroachdb-spanner.md`](cockroachdb-spanner.md), [`zanzibar-authzed-spicedb.md`](zanzibar-authzed-spicedb.md)
- **Last Updated:** `2026-12-28`

## 1. Executive Summary

> **Naming Verification (Verified Dec 2026):** Informal references to "Comfy stack" in bare-metal Kubernetes/Talos/DRBD/LINSTOR contexts refer to **[Cozystack](https://cozystack.io/)** (`v1.7.0` -> **`v1.8.1`** as of late December 2026) — not to be confused with **ComfyUI** (Comfy-Org's node-based generative AI inference UI).

**Cozystack** is an Apache-2.0 open-source, Kubernetes-native private-cloud and PaaS platform layered on **Talos Linux** (an immutable, API-only Linux OS with no SSH, shell, or package manager). By late 2026 (`v1.8.0` / `v1.8.1`), Cozystack has achieved **CNCF Certified Kubernetes** conformance (`v1.34` and `v1.35`) and **CNCF Kubernetes AI Conformance**, ships **dedicated `etcd` per tenant Kubernetes cluster**, adds **`cozyplane` tenant VPCs**, signs all release files/images with SBOMs, and open-sourced **Blockstor** (LVM/ZFS + DRBD replication with a LINSTOR-compatible REST API) ([Cozystack Platform Topics](https://cozystack.io/topics/platform/); [Cozystack GitHub Releases](https://github.com/cozystack/cozystack/releases); [Cozystack Technical Review](https://github.com/cozystack/cozystack/blob/main/GENERAL_TECHNICAL_REVIEW.md)).

For `developing-today/code` (`#1817` basement Threadripper cluster program, `#1086`–`#1090`, `#1810`), Cozystack unifies containers, **KubeVirt VMs**, multi-tenant **Kamaji** Kubernetes clusters, replicated **LINSTOR/DRBD** block storage, **SeaweedFS** S3 object storage, and managed open-source data services (PostgreSQL, ClickHouse, FoundationDB, Kafka, NATS, Redis/Valkey, Qdrant, OpenBao) under a single Flux/CRD GitOps control plane.

## 2. Architecture, Mechanics & Control-Plane State Model

### 2.1 Layered Bare-Metal Stack

Cozystack models every host, network, VM, cluster, and database as a Kubernetes Custom Resource reconciled continuously by **Flux** (`HelmRelease`s) through an aggregated Kubernetes API layer ([Cozystack Platform Stack](https://cozystack.io/docs/guides/platform-stack/); [Cozystack Technical Review](https://github.com/cozystack/cozystack/blob/main/GENERAL_TECHNICAL_REVIEW.md)):

| Layer                                 | Components                                                                                                             | Mechanics & Operational Role                                                                                                                                                                                                                                                                                                                       |
| ------------------------------------- | ---------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Host OS & Bootstrap**               | **Talos Linux** (MPL-2.0), **`Talm`**, `talos-bootstrap`, `talosctl`                                                   | Immutable squashfs root filesystem; zero SSH/shell; all configuration pushed declaratively over mTLS gRPC. `Talm` renders Talos `v1.14` config contracts, loads `drbd_transport_tcp` explicitly, and guards `talm upgrade` install images.                                                                                                         |
| **Multi-Tenant Compute**              | **Kamaji**, **Cluster API**, **KubeVirt** + CDI                                                                        | **Kubernetes-in-Kubernetes**: Kamaji runs tenant control planes as replicated pods in the management cluster (eliminating dedicated control-plane VMs), with **dedicated `etcd` per tenant cluster** (`v1.8.0+`). KubeVirt runs VMs as pods with inner libvirt domains, simplified into two Cozystack primitives: **VM Disk** and **VM Instance**. |
| **Networking**                        | **Cilium** (eBPF), **Kube-OVN**, **Multus**, **MetalLB**, **ingress-nginx** / **Gateway API**, **Kilo** / **KubeSpan** | Cilium handles eBPF pod networking and `NetworkPolicy`; Kube-OVN provides tenant VPCs, logical routers/switches, and floating IPs (`cozyplane` VPCs in `v1.8.0`); Multus attaches secondary/VLAN NICs to KubeVirt VMs; MetalLB advertises bare-metal LoadBalancer IPs via ARP/NDP or BGP.                                                          |
| **Storage & Backups**                 | **LINSTOR + DRBD** (via Piraeus / **Blockstor**), **SeaweedFS**, **Velero**                                            | Synchronous kernel-level DRBD block replication (2–3 replicas) across raw secondary disks; storage-aware pod scheduling places pods near replicas; SeaweedFS provides S3-compatible object storage for buckets and platform-managed PITR/scheduled backups (Postgres, MariaDB, ClickHouse, KubeVirt VMs).                                          |
| **Identity, Secrets & Observability** | **Keycloak** (OIDC/SAML), **OpenBao** + External Secrets, **Grafana / VictoriaLogs / VMAgent**                         | Nested `Tenant` namespaces with `ResourceQuota`, `SecurityGroup` firewall APIs, per-tenant monitoring/logs in console (`v1.8.0`), and ephemeral PostgreSQL password issuance without storing plaintext credentials (`v1.8.0`).                                                                                                                     |

### 2.2 Hardware Sizing Tiers & Quorum Requirements

From Cozystack's official technical review ([`GENERAL_TECHNICAL_REVIEW.md`](https://github.com/cozystack/cozystack/blob/main/GENERAL_TECHNICAL_REVIEW.md)):

| Tier                 | Node Count | Per-Node CPU / RAM       | Storage                         | Network   | Target Capacity            |
| -------------------- | ---------- | ------------------------ | ------------------------------- | --------- | -------------------------- |
| **Minimal / PoC**    | 3 nodes    | 8 cores / 24 GB          | 50 GB OS + 256 GB raw SSD       | 1 Gbps    | 1–2 tenants, <= 3 clusters |
| **Small Production** | 3 nodes    | 16–32 cores / 64 GB      | 100 GB OS + 1–2 TB raw SSD/NVMe | 1–10 Gbps | 5–10 tenants               |
| **Large Production** | 6+ nodes   | 32–64 cores / 128–256 GB | 200 GB OS + 4–10 TB NVMe        | 10 Gbps   | 20+ tenants                |

Hardware invariants: low inter-node latency for `etcd` and synchronous DRBD writes, a dedicated raw secondary disk per node for LINSTOR/DRBD (single-disk layouts are possible but discouraged), and hardware virtualization (`CPU model host` / nested virt if running VM-based nodes).

## 3. History & 2025–2026 Release Evolution

- **`v0.39`–`v1.4` (Foundation & GPU Sharing)**: Introduced LINSTOR storage-aware scheduling, SeaweedFS traffic locality, Cilium topology-aware routing, `Talm` encryption overhaul, declarative backups, and **HAMi-based fractional GPU sharing** ([Cozystack Platform Topics](https://cozystack.io/topics/platform/)).
- **`v1.5.0` (Gateway API & GPU Passthrough)**: Added opt-in **Gateway API** ingress via Cilium, TLS for managed databases, Flux `v2.8`, and direct **GPU passthrough**.
- **`v1.6.0`–`v1.6.6` (Talos Tenant Workers & Security Hardening)**: Moved tenant Kubernetes worker nodes onto Talos Linux, added tenant-controlled OIDC, `SecurityGroup` firewall API, hierarchical quotas, and in-place `etcd-operator` adoption. `v1.6.6` (Nov 2026) patched multiple security advisories across monitoring, Harbor, bucket, backup controller, OpenSearch (`CVE-2026-114938`), `ingress-nginx` TLS session tickets (`CVE-2026-97629`), and system PostgreSQL `17.12` (`CVE-2026-116331`), while restricting tenant super-admin KubeVirt VM grants to read-only ([Cozystack `v1.6.6` Notes](https://sourceforge.net/projects/cozystack/files/v1.6.6/)).
- **`v1.7.0` (ARM64 & Migrations)**: Added **`arm64` builds**, tenant Kubernetes on Proxmox, automated VMware imports, an extensible Marketplace, and unified backups across major databases.
- **`v1.8.0`–`v1.8.1` (Dec 2026 — Isolation & Supply Chain)**: Delivered **dedicated `etcd` per tenant Kubernetes cluster**, **`cozyplane` VPC networking**, non-stored PostgreSQL passwords, console logs/metrics, signed release artifacts + SBOMs, and `v1.8.1` (Dec 22, 2026) bumping Keycloak to `26.8.4` for `CVE-2026-127227` ([Cozystack Releases](https://github.com/cozystack/cozystack/releases)).

## 4. Trade-Offs, Failure Modes & Platform Comparison

### 4.1 Cozystack vs. OpenStack, Proxmox VE & XCP-ng

| Dimension            | Cozystack (`Talos` + K8s + KubeVirt)                                         | OpenStack (Nova/Neutron/Magnum)                            | Proxmox VE / [`XCP-ng`](xcp-ng.md)                        |
| -------------------- | ---------------------------------------------------------------------------- | ---------------------------------------------------------- | --------------------------------------------------------- |
| **Control Plane**    | Single Kubernetes API + Flux GitOps                                          | Multi-service (Keystone, RabbitMQ, MariaDB, Nova, Neutron) | Appliance web UI + CLI/Terraform                          |
| **Managed K8s**      | Native (Kamaji control planes as pods)                                       | Magnum (dedicated control-plane VMs)                       | External tooling (Rancher/Cluster API)                    |
| **Storage**          | Built-in LINSTOR/DRBD + SeaweedFS                                            | Cinder + Ceph/external SAN                                 | ZFS / Ceph / XO storage                                   |
| **Operational Risk** | Tight coupling of CNI (Cilium+Kube-OVN), Piraeus/DRBD, and management `etcd` | High upgrade & multi-service maintenance burden            | Simpler VM recovery; weaker multi-tenant K8s-as-a-Service |

### 4.2 Operational Failure Modes & Guardrails

- **In-Cluster Circular Dependency ("Chicken-and-Egg" Bare-Metal Trap)**: Unlike cloud Kubernetes where storage and load balancers live outside the cluster, Cozystack runs Cilium, Kube-OVN, MetalLB, LINSTOR/DRBD, and Kamaji _inside_ the management cluster ([Cozystack DIY Cloud Part 1](https://cozystack.io/blog/2024/04/diy-create-your-own-cloud-with-kubernetes-part-1/)). A bad CNI or `etcd` quorum loss on a 3-node cluster simultaneously impacts storage and tenant control planes — making `etcd` snapshots, odd-node quorum (`>= 3`), and out-of-band BMC/IP-KVM recovery mandatory.
- **Rapid Security Patch Cadence**: Because Cozystack bundles dozens of upstream components (Keycloak, OpenSearch, PostgreSQL, Harbor, `ingress-nginx`), operators must track weekly patches across its three parallel release branches (`v1.6.6` and `v1.8.1` both carried urgent CVE fixes).
- **Dual-CNI Debugging Surface**: Running Cilium alongside Kube-OVN + Multus provides VPC isolation and eBPF performance, but packet drops across OVN logical switches, Cilium eBPF maps, and MetalLB ARP/BGP require disciplined `kubectl` + Hubble/VictoriaLogs observability (and `/cozystack:wizard` or `Talm` to avoid cert-SAN traps and LINSTOR registration races).
- **No Formal Compliance Attestation**: Cozystack explicitly notes in `GENERAL_TECHNICAL_REVIEW.md` that it provides control mappings (PCI-DSS, GDPR, CIS, DORA) as adopter guidance, **not** formal platform certifications.

## 5. Cross-Platform, Wasm & Android Implications

- **ARM64 Node Support (`v1.7.0+`)**: Cozystack's `linux/arm64` Talos images (`ghcr.io/cozystack/cozystack/talos`) enable mixed or pure ARM64 bare-metal clusters alongside x86_64 Threadripper nodes.
- **Edge & Client Decoupling**: Cozystack serves as the sovereign on-prem backend for `Fleet` build runners, `SeaweedFS` S3 artifact mirrors, and stateful services (PostgreSQL, FoundationDB, NATS), completely decoupled from `id`'s cross-platform Wasm/Android/desktop clients.

## 6. Evidence Quality & Claim Separation

- **Verified Facts**:
  - Cozystack's component stack (Talos Linux, Kamaji, Cluster API, KubeVirt, Cilium, Kube-OVN, Multus, MetalLB, LINSTOR/DRBD, SeaweedFS, Keycloak, OpenBao, Flux), hardware tiers (3-node minimal `8c/24GB` to 6+-node `32–64c/128–256GB`), and non-attestation compliance stance are verified directly from [`GENERAL_TECHNICAL_REVIEW.md`](https://github.com/cozystack/cozystack/blob/main/GENERAL_TECHNICAL_REVIEW.md) and [`platform-stack`](https://cozystack.io/docs/guides/platform-stack/).
  - Releases `v1.5.0`–`v1.8.1` (dedicated tenant `etcd`, `cozyplane` VPCs, SBOMs, `arm64`, `Blockstor`, CNCF Kubernetes `v1.34`/`v1.35` & AI Conformance, `v1.6.6` and `v1.8.1` CVE patches) are verified from [Cozystack Platform Topics](https://cozystack.io/topics/platform/), [GitHub Releases](https://github.com/cozystack/cozystack/releases), and [`v1.6.6` Release Notes](https://sourceforge.net/projects/cozystack/files/v1.6.6/).
- **Vendor Claims**:
  - Cozystack's OpenStack comparison claims "weekly upgrades without a maintenance window" via Flux reconciliation and "production-grade Kubernetes in minutes"; real-world zero-downtime upgrades on bare metal still depend on DRBD resync bandwidth, `etcd` latency, and PDB discipline.
- **Speculation / Open Validation Items**:
  - Whether **Blockstor** (Cozystack's open-sourced LINSTOR-compatible REST API over LVM/ZFS + DRBD) fully replaces Piraeus/LINSTOR for our basement Threadripper ZFS/NVMe pools without edge-case migration friction requires lab validation under `#1087`.

## 7. Concrete Relevance to `developing-today/code`

| Surface               | Concrete Engineering Action                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`id`**              | Host self-hosted `id` relay, NATS messaging, and SeaweedFS blob/asset endpoints on isolated Cozystack tenant namespaces without cloud egress bills or proprietary DB lock-in.                                                                                                                                                                                                                                                                                                   |
| **`Roc`**             | Run reproducible Roc/Nix CI build workers inside Cozystack tenant Kubernetes clusters or KubeVirt VMs with dedicated NVMe LINSTOR/DRBD scratch volumes and `arm64` + `amd64` node pools.                                                                                                                                                                                                                                                                                        |
| **`Launchpad`**       | Target `#1817` (`EPIC: Basement Talos/Cozystack cluster program`), `#1086` (`TALM + Talos bootstrap`), `#1087` (`Cozystack platform`), `#1088` (`platform services`), `#1090` (`observability, backup & recovery`), and `#1810` (selecting the first 3–5 basement Threadripper nodes from ~12 machines): standardize on **Cozystack `v1.8.1+`** for dedicated per-tenant `etcd`, `Talm` declarative Talos `v1.14` configs, and automated `etcd`/Velero/SeaweedFS backup drills. |
| **`Super` & `Fleet`** | Map `Fleet` multi-tenant workloads and GPU jobs onto Cozystack's nested `Tenant` quotas, `cozyplane` VPC isolation, and HAMi fractional GPU / passthrough scheduling; pair OpenBao + Keycloak OIDC with [`zanzibar-authzed-spicedb.md`](zanzibar-authzed-spicedb.md) and evaluate managed PostgreSQL/FoundationDB vs. [`cockroachdb-spanner.md`](cockroachdb-spanner.md).                                                                                                       |

## 8. Primary Citations

1. [Cozystack Platform Stack Documentation (Updated Dec 14, 2026)](https://cozystack.io/docs/guides/platform-stack/)
2. [Cozystack `GENERAL_TECHNICAL_REVIEW.md` — Architecture, Hardware Tiers, HA & Compliance](https://github.com/cozystack/cozystack/blob/main/GENERAL_TECHNICAL_REVIEW.md)
3. [Cozystack Platform Release Highlights (`v1.3`–`v1.8`, Blockstor, CNCF Conformance)](https://cozystack.io/topics/platform/)
4. [Cozystack GitHub Releases (`v1.8.1`, Dec 22, 2026)](https://github.com/cozystack/cozystack/releases)
5. [Cozystack `v1.6.6` Security & `Talm` Release Notes (Nov 2026)](https://sourceforge.net/projects/cozystack/files/v1.6.6/)
6. [Cozystack vs. OpenStack: An Honest Comparison for 2026 (Jun 17, 2026)](https://cozystack.io/blog/2026/06/cozystack-vs-openstack/)
7. [Cozystack Blog — DIY: Create Your Own Cloud with Kubernetes (Part 1)](https://cozystack.io/blog/2024/04/diy-create-your-own-cloud-with-kubernetes-part-1/)
8. [Cozystack Installation Documentation](https://cozystack.io/docs/install/)

## Change Log

- `r1` (2026-12-20): Starter draft with naming verification (`Cozystack` vs. `ComfyUI`) and `#1817` tracking links.
- `r2` (2026-12-28): Promoted to full deep dive covering Cozystack `v1.5`–`v1.8.1` (dedicated tenant `etcd`, `cozyplane` VPCs, `Blockstor`, CNCF AI/K8s conformance, `v1.6.6`/`v1.8.1` CVE posture), Talos/`Talm` + Kamaji + KubeVirt + Cilium/Kube-OVN + LINSTOR/DRBD architecture, hardware sizing tiers, failure modes, claim separation, and `id`/`Roc`/`Launchpad`/`Super`/`Fleet` guidance.
