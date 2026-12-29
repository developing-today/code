---
slug: blockstor-go-linstor-drbd
title: "Blockstor: Go-Native LINSTOR-Compatible Storage System for Kubernetes"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-27"
next_refresh_at: "2027-03-27"
related_items:
  - cozystack-16-talos-115-blockstor-private-cloud.md
  - xcpng-83-lts-xostor-linstor-xo6-2026.md
---

# Blockstor: Go-Native LINSTOR-Compatible Storage System for Kubernetes

- **Status**: `r2` (promoted from `r1` starter draft on `2026-12-27`)
- **Tracking**: `Refs #20785`
- **Related**:
  - [Cozystack `1.6`, Talos `1.15` & Blockstor Private Cloud](cozystack-16-talos-115-blockstor-private-cloud.md)
  - [XCP-ng `8.3` LTS, XOSTOR LINSTOR & XO6 (2026)](xcpng-83-lts-xostor-linstor-xo6-2026.md)

## Executive Summary

Announced by the [Cozystack](cozystack-16-talos-115-blockstor-private-cloud.md) team on August 4, 2026 (`cozystack/blockstor`), **Blockstor** is a from-scratch Go reimplementation of a LINSTOR-compatible distributed block storage control plane built specifically for Kubernetes. It preserves wire compatibility with LINSTOR's REST API—allowing `linstor` CLI, `linstor-csi`, `piraeus-operator`, `ha-controller`, and `golinstor` clients to operate unchanged—while replacing LINBIT's JVM-based controller/satellite daemons and external database with **Kubernetes CRDs, `controller-runtime` reconcilers, and Status Server-Side Apply (SSA)**.

Addressing the four `r1` promotion questions directly:

1. **Kubernetes-Native State Store**: Confirmed. Blockstor stores all cluster topology and volume state directly in Kubernetes CRDs (`Resource`, `ResourceDefinition`, `ResourceGroup`, `StoragePool`, `Snapshot`, `Node`, `PhysicalDevice`), completely eliminating LINSTOR's separate SQL/H2/etcd database and central in-memory controller state.
2. **Architecture & Watch Isolation**: Each `blockstor-satellite` DaemonSet runs a `controller-runtime` manager filtered strictly by `Spec.NodeName` (watching only CRDs assigned to its own node) and reports observed state back via multi-writer Status SSA, replacing synchronous controller-to-node polling RPCs and bounding per-node watch traffic.
3. **API & Storage Capabilities**: Implements LVM and ZFS backends, `DRBD -> LUKS -> STORAGE` encryption layering, DRBD-free single-replica volumes, auto-placement constraints, TieBreaker/quorum policies, shared-LUN (`thick LVM` + `thin qcow2-on-LVM`), `VDUSE` via `qemu-storage-daemon`, and an in-place migration tool from upstream LINSTOR. However, the authors explicitly flag the **DRBD kernel layer** (real-world satellite attachment, synchronization, and split-brain edge cases) as the primary remaining production risk.
4. **XCP-ng XOSTOR Interoperability Boundary**: Blockstor is **strictly Kubernetes-native** (CRD/etcd-backed) and cannot directly manage non-Kubernetes [XCP-ng XOSTOR](xcpng-83-lts-xostor-linstor-xo6-2026.md) hypervisor clusters, though both ecosystems share LINSTOR REST client tooling (`linstor` CLI / `golinstor`).

## Architecture, Components & State Model

### Three-Image Kubernetes-Native Control Plane

Blockstor ships as three Go container images published to GHCR, replacing LINBIT's Java `linstor-controller` + `linstor-satellite` pair:

- **`blockstor-apiserver`**: Stateless mTLS LINSTOR REST API frontend. Translates incoming LINSTOR HTTP/REST requests from `linstor-csi`, `linstor` CLI, `ha-controller`, and `piraeus-operator` into Kubernetes CRD operations.
- **`blockstor-controller`**: Kubernetes `controller-runtime` reconciliation loop handling auto-placement, TieBreaker/quorum calculations, replica scheduling, and snapshot orchestration across CRDs.
- **`blockstor-satellite`**: Node-level DaemonSet running a `controller-runtime` manager scoped via `Spec.NodeName` field filtering. Reconciles local LVM/ZFS pools, LUKS layers, DRBD resources, and `VDUSE`/`qemu-storage-daemon` exports, publishing observed state via **Status Server-Side Apply (SSA)**.

### First-Class CRD Schema

Blockstor models storage state as seven first-class Kubernetes CRDs with `kubebuilder` enum, min, and max validation markers:

- `Node` & `PhysicalDevice` (node topology and backing block devices)
- `StoragePool` (LVM thick/thin and ZFS pools per node)
- `ResourceGroup` (placement templates, replica count, auto-placement constraints, TieBreaker/quorum policies)
- `ResourceDefinition` & `Resource` (logical volumes and per-node concrete replicas)
- `Snapshot` (point-in-time LVM/ZFS snapshots)

### Control-Plane Comparison: Blockstor vs. Upstream LINBIT LINSTOR

| Dimension                               | Cozystack Blockstor (Go)                                                                                                                  | Upstream LINBIT LINSTOR (Java)                                              |
| :-------------------------------------- | :---------------------------------------------------------------------------------------------------------------------------------------- | :-------------------------------------------------------------------------- |
| **Control-Plane Runtime**               | Go (`controller-runtime`, 3 GHCR images)                                                                                                  | JVM (`linstor-controller` + `linstor-satellite`)                            |
| **Metadata Store**                      | Native Kubernetes CRDs / cluster `etcd`                                                                                                   | Separate SQL (PostgreSQL/H2) or Kubernetes CRD backend via LINSTOR DB layer |
| **Controller-to-Node Sync**             | Declarative CRD watch (`Spec.NodeName`-filtered) + Status SSA                                                                             | Stateful TCP/TLS RPCs from controller to satellites                         |
| **LINSTOR Client Compat**               | REST-compatible (`linstor` CLI, `linstor-csi`, `piraeus-operator`, `ha-controller`, `golinstor`)                                          | Canonical reference implementation                                          |
| **Storage & Virtualization**            | LVM, ZFS, `DRBD -> LUKS -> STORAGE`, DRBD-free 1-replica, shared-LUN (`thick LVM` + `thin qcow2-on-LVM`), `VDUSE` (`qemu-storage-daemon`) | LVM, ZFS, DRBD 9, LUKS, NVMe-oF, Spdk, broad enterprise feature matrix      |
| **Non-Kubernetes Hosts (e.g., XCP-ng)** | Not supported (requires Kubernetes API server + CRDs)                                                                                     | Supported (standalone Linux / XCP-ng XOSTOR)                                |
| **Maturity & Primary Risk**             | New (Aug 2026); authors name DRBD kernel layer & split-brain handling as main remaining risk                                              | Battle-tested multi-year production DRBD 9 control plane                    |

## History, Evolution & Test Verification Scope

- **Open-Source Launch (August 4, 2026)**: Cozystack open-sourced `cozystack/blockstor` to eliminate JVM memory overhead, closed-loop state synchronization bugs, and dual-database operational complexity in Kubernetes private clouds (especially Talos Linux + KubeVirt deployments).
- **Codebase & Automated Test Footprint**: At announcement, Cozystack reported **`170,000` lines of Go** and **`46,000` lines of shell tests**, including **`108` integration tests** driving the real Python `linstor` client against Kubernetes `envtest`, plus Docker loopback contract tests exercising `drbdmeta` and `drbdadm`.
- **In-Place Migration Path**: Includes a migration tool designed to import existing upstream LINSTOR deployments into Blockstor CRDs without recreating underlying LVM/ZFS/DRBD volumes.

## Trade-Offs, Failure Modes & Benchmarks

### Failure Modes & Operational Risks

1. **DRBD Kernel Layer & Split-Brain Edge Cases (Author-Flagged Primary Risk)**: Loopback Docker contract tests validate `drbdmeta`/`drbdadm` CLI invocations, but the Cozystack authors explicitly warn that real-world kernel DRBD attachment, filesystem assembly on satellites, live resynchronization under packet loss, and split-brain recovery remain the highest-risk surface compared to upstream LINSTOR's years of field hardening.
2. **Kubernetes `etcd` & API Server Coupling**: Storing all volume state in Kubernetes CRDs removes a separate database, but ties storage control-plane mutations directly to `etcd` latency and API server availability. While `Spec.NodeName` field-selector filtering prevents every satellite from watching cluster-wide `Resource` churn, large-scale failover bursts (e.g., simultaneous multi-node reboots) still funnel Status SSA writes through the API server.
3. **Partial REST Surface Drift**: Although `108` integration tests exercise the real `linstor` Python client, niche LINSTOR REST endpoints or newly added upstream DRBD 9.x properties may lag behind LINBIT's canonical controller.

### Memory & Startup Footprint (Evidence Status)

- **Qualitatively Lower Overhead, No Published Head-to-Head Benchmark**: Replacing JVM controller/satellite processes with static Go binaries eliminates JVM heap sizing and GC pause overhead and accelerates pod cold-start. However, Cozystack's August 2026 announcement did **not** publish controlled side-by-side RSS RAM or cold-start millisecond benchmarks comparing `blockstor-satellite` against JVM `linstor-satellite`; those figures remain to be measured in homelab testing.

## Cross-Platform, Wasm & Android Implications

- **Server / Bare-Metal Linux & Kubernetes Only**: Blockstor is strictly a Linux/Kubernetes control plane (`amd64`/`arm64` cluster nodes with kernel DRBD, LVM/ZFS, and optional `VDUSE` via `qemu-storage-daemon`). It has no Wasm or Android runtime footprint, though its LINSTOR-compatible HTTP/REST API can be inspected by lightweight web or mobile ops dashboards (`Super` / `Launchpad`) via standard mTLS or proxied REST endpoints.

## Epistemic Boundaries

- **Verified Facts**:
  - Cozystack announced and open-sourced `cozystack/blockstor` on August 4, 2026 as a Go reimplementation speaking LINSTOR's REST API (`linstor` CLI, `linstor-csi`, `piraeus-operator`, `ha-controller`, `golinstor`).
  - Architecture consists of three GHCR images (`blockstor-controller`, `blockstor-apiserver`, `blockstor-satellite`) backed by seven CRDs (`Resource`, `ResourceDefinition`, `ResourceGroup`, `StoragePool`, `Snapshot`, `Node`, `PhysicalDevice`) using `Spec.NodeName`-filtered `controller-runtime` watches and Status Server-Side Apply.
  - Supported features documented by Cozystack include LVM & ZFS backends, `DRBD -> LUKS -> STORAGE`, DRBD-free single-replica mode, auto-placement, TieBreaker/quorum policies, shared-LUN (`thick LVM` + `thin qcow2-on-LVM`), `VDUSE` via `qemu-storage-daemon`, and an in-place LINSTOR migration tool.
  - The authors explicitly identify the **DRBD kernel layer** (satellite attachment, filesystem assembly, real-world sync, split-brain) as the main remaining risk.
- **Vendor & Author Claims**:
  - Codebase and test counts (`170,000` lines Go, `46,000` lines shell tests, `108` integration tests against `envtest` + Docker loopback `drbdmeta`/`drbdadm` contract tests) and seamless compatibility with existing Piraeus/LINSTOR clients are reported by the Cozystack authors in the launch post and repository README.
- **Speculation & Open Questions**:
  - Exact RAM savings (MB RSS per node) and cold-start latency deltas vs. JVM `linstor-satellite` on a small Threadripper homelab cluster have not been independently measured.
  - Long-term production stability of `VDUSE` + `thin qcow2-on-LVM` under heavy KubeVirt live-migration workloads remains unverified outside Cozystack's own test suites.

## Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`Fleet` (Homelab Kubernetes & Talos Storage Layer)**: Blockstor is a strong candidate for **non-critical / staging Kubernetes clusters** (especially Talos + Cozystack nodes) where eliminating the JVM footprint and external LINSTOR database simplifies cluster bootstrapping and GitOps state inspection via `kubectl get resources,storagepools`. Keep upstream LINBIT LINSTOR (or ZFS local + async replication) for high-value stateful workloads until Blockstor's DRBD kernel attachment and split-brain recovery accumulate production mileage.
- **`Fleet` (XCP-ng Boundary)**: Do **not** expect Blockstor to replace LINSTOR inside XCP-ng XOSTOR clusters; because Blockstor requires Kubernetes CRDs/etcd, keep XCP-ng storage on native XOSTOR/LINSTOR while optionally sharing `linstor` CLI operational runbooks.
- **`Super` (Infrastructure Control Plane & Observability)**: Because Blockstor exposes every `Resource`, `StoragePool`, and `PhysicalDevice` as a first-class Kubernetes CRD with Status SSA, `Super` can observe volume health, replica placement, and quorum status directly via standard Kubernetes informers rather than maintaining a bespoke LINSTOR REST polling adapter.
- **`id`, `Roc` & `Launchpad` (Indirect / Downstream)**: Benefits indirectly from leaner, faster-booting persistent volumes (`VDUSE` / `DRBD-free` single-replica scratch pools) for CI runners, Cloudflare Nix cache mirrors, and preview environments hosted on `Fleet`.

## Primary Citations

- [Cozystack Blog — Blockstor: LINSTOR-Compatible Storage for Kubernetes (Aug 4, 2026)](https://cozystack.io/blog/2026/08/blockstor-linstor-compatible-storage-for-kubernetes/)
- [GitHub — `cozystack/blockstor` Repository](https://github.com/cozystack/blockstor)
- [Cozystack Platform Overview](https://cozystack.io/topics/platform/)
