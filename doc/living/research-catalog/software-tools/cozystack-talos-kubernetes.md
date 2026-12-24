# Cozystack, Talos Linux & Immutable Kubernetes PaaS

- **Status:** `Starter Draft — Pending Dedicated Research Run`
- **Category:** `software-tool`
- **Lane:** `lane-4` (`databases-authz-infra`)
- **Tracking Issue(s):** `#1817`, `#1086`, `#1087`, `#1088`, `#1090`, `#1810`, `#20785`
- **Related Entries:** [`drbd-linbit-linstor.md`](drbd-linbit-linstor.md), [`xcp-ng.md`](xcp-ng.md), [`cockroachdb-spanner.md`](cockroachdb-spanner.md), [`zanzibar-authzed-spicedb.md`](zanzibar-authzed-spicedb.md)
- **Last Updated:** `2026-12-20`

## 1. Overview

> **Naming Verification (Verified Dec 2026):** Informal references to "Comfy stack" in bare-metal Kubernetes/Talos/DRBD/LINSTOR contexts refer to **[Cozystack](https://cozystack.io/)** (`v1.7.0` as of late 2026) — not to be confused with **ComfyUI** (Comfy-Org's node-based generative AI inference UI).

**Cozystack** is an open-source, bare-metal private-cloud and PaaS platform layered directly onto **Talos Linux** (an immutable, API-driven Linux distribution purpose-built for Kubernetes with no SSH, shell, or package manager) and **Kubernetes**. It bundles multi-tenant managed Kubernetes, KubeVirt VMs, networking (**Kube-OVN** / **Cilium** / **KubeSpan**), replicated block storage (**LINSTOR + DRBD**), object storage (**SeaweedFS**), and managed databases (PostgreSQL, ClickHouse, FoundationDB, Kafka, NATS, Redis/Valkey, Qdrant, OpenBAO).

## 2. Architecture / Mechanics / Specification

- **Talos Linux**: All host configuration is declarative YAML pushed over mTLS gRPC (`talosctl` / `Talm` / `talos-bootstrap`), with squashfs immutable root filesystems and KubeSpan WireGuard mesh networking.
- **Cozystack v1.7**: Deployed via CRDs + Cozystack Operator + `Package` (`isp-full` on Talos, or `isp-full-generic` / `isp-slim-generic` on generic Kubernetes); manages its own CNI (Cilium/Kube-OVN), storage (LINSTOR/DRBD via Piraeus), and ingress.
- **Pending deep research**: Talos Linux `v1.x` upgrade/recovery semantics, `Talm` declarative bare-metal provisioning, Kube-OVN + Cilium data-plane overhead, Cozystack tenant isolation & GPU passthrough/vGPU, and `etcd` relocation/quorum recovery failure modes.

## 3. State of the Art & Prior Art

Comparable to Proxmox VE + Ceph, Harvester (Rancher/Longhorn), OpenStack, and XCP-ng. Strengths: pure Kubernetes-native declarative control plane (Talos + Flux/CRDs) unifying containers, VMs (KubeVirt), and managed data services on bare metal. Trade-offs: steeper networking/storage debugging surface (Kube-OVN, Piraeus/LINSTOR CRDs, `etcd` quorum) than traditional hypervisors.

## 4. Related Entities for Recursive Discovery

- [`drbd-linbit-linstor.md`](drbd-linbit-linstor.md) — Replicated block storage layer underneath Cozystack.
- [`xcp-ng.md`](xcp-ng.md) — Traditional Xen hypervisor alternative to KubeVirt-on-Talos.
- `kubevirt` (queued), `kube-ovn-cilium-ebpf` (queued), `seaweedfs` (queued), `foundationdb` (queued).

## 5. Primary Citations & Links

- Cozystack v1.7 Deployment & Platform Architecture Docs: https://cozystack.io/docs/install/
- Cozystack v1.7 Generic Kubernetes & Variants Reference: https://cozystack.io/docs/v1.7/install/kubernetes/generic/

## Supplemental: Relevance to `developing-today/code`

- Directly tracked in this repository under **`#1817`** (`EPIC: Basement Talos/Cozystack cluster program`), **`#1086`** (`TALM + Talos bootstrap`), **`#1087`** (`Cozystack platform`), **`#1088`** (`platform services`), **`#1090`** (`observability, backup & recovery`), and **`#1810`** (selecting the first 3–5 basement Threadripper nodes from ~12 machines).
- Cozystack v1.7's built-in managed services (PostgreSQL, FoundationDB, NATS, SeaweedFS) map cleanly to self-hosted Fleet / `id` lab workloads without proprietary DB license restrictions.
