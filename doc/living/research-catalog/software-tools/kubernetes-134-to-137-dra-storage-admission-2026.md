---
slug: kubernetes-134-to-137-dra-storage-admission-2026
title: "Kubernetes 1.34–1.37 (2025–2026): Dynamic Resource Allocation (DRA), VolumeAttributesClass, and CEL Admission"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-21"
next_refresh_at: "2027-03-21"
related_items:
  - kubernetes-volumeattributesclass-csi-modify.md
  - kueue-dra-gpu-partitioning-homelab.md
  - piraeus-v2-linstor-drbd9-quorum-tiebreaker.md
  - ../crosscutting/security-fail-closed-jurisdictions.md
---

# Kubernetes 1.34–1.37 (2025–2026): Dynamic Resource Allocation (DRA), `VolumeAttributesClass`, and CEL Admission

## Summary

From **Kubernetes 1.34** (August 2025) through **1.36–1.37** (late 2026), Kubernetes replaced legacy device plugins and external mutating webhooks with three foundational primitives: **Dynamic Resource Allocation (DRA `v1` GA in `1.34`)** for flexible GPU/NIC/FPGA selection, partitioning, and tainting; **`VolumeAttributesClass` (Stable in `1.34`)** for online CSI volume performance scaling; and **`MutatingAdmissionPolicies` (Beta in `1.34`)** for in-process CEL + JSON Patch mutations inside the API server.

## Architecture & Evolution

- **Dynamic Resource Allocation (DRA, `1.34`–`1.37`)**:
  - **Core `v1` GA (`1.34`, enabled by default)**: Structured `ResourceClaim` and `ResourceClaimTemplate` APIs replace rigid integer `extendedResource` counters for GPUs, TPUs, RDMA NICs, and FPGAs, with kubelet `PodResources` reporting DRA allocations for node observability.
  - **Scheduling & Multi-Tenancy (`1.34`–`1.37`)**:
    - **Prioritized Lists** (Beta `1.34`, **Stable `1.36`**): Pods declare ordered hardware preferences (e.g., prefer 1x H100, fall back to 2x mid-tier GPUs or A100).
    - **Partitionable Devices** (Beta `1.36`) & **Consumable Capacity** (KEP `#5075`): Share or slice a single physical GPU across independent claims/pods with scheduler-enforced overlap exclusion.
    - **Device Taints & `NoExecute` Eviction** (Stable `1.37`): Isolate faulty hardware or reserve devices for dedicated teams without tainting the whole node.
    - **Pod-Group Claims** (Beta `1.37`, opt-in): Share a single claim across a pod group (lifting the 256-pod/claim limit) and enforce shared attributes like NUMA locality.
    - **Security & Upgrades**: Admin access requires namespace label `resource.k8s.io/admin-access: "true"` (`1.34`); `1.36` narrows claim-status RBAC between scheduler and drivers; `1.33+` allows overlapping DRA driver upgrades without disrupting running pods; **Binding Conditions** delay pod binding until external attachable devices/FPGAs confirm readiness.
- **Storage & Networking (`1.34+`)**:
  - **[`VolumeAttributesClass`](kubernetes-volumeattributesclass-csi-modify.md) (Stable `1.34`)**: Standardizes online vertical modification of CSI volume attributes (e.g., provisioned IOPS/throughput) via CSI `ModifyVolume`.
  - **`PreferSameNode` & `PreferSameZone` (KEP-3015)**: Replaces `PreferClose` so Service traffic prefers node-local endpoints before falling back to zone/remote endpoints—cutting cross-node hops for stateful and storage-adjacent workloads.
- **In-Process Admission (`MutatingAdmissionPolicies`)**: Uses CEL expressions + JSON Patch + Server-Side Apply inside `kube-apiserver`, eliminating network latency and single-point-of-failure webhook outages for common policy mutations.

## Design Trade-Offs & Failure Modes

- **Driver Ecosystem Lag**: `VolumeAttributesClass` requires the underlying CSI driver (e.g., `linstor-csi`) to implement CSI `ModifyVolume`; DRA partitioning and binding conditions depend on vendor/hardware DRA driver maturity.
- **Admin-Access Privilege Escalation**: Mislabeling untrusted tenant namespaces with `resource.k8s.io/admin-access: "true"` allows claims to inspect or attach to devices already in use by other namespaces—this label must be strictly admission-gated.
- **Quota & Fair-Sharing Gaps**: Core Kubernetes `ResourceQuota` caps per-team device requests, but batch/AI fair sharing across competing teams still requires **[Kueue](kueue-dra-gpu-partitioning-homelab.md)**.

## Cross-Platform, Wasm & Android Implications

- Applies to Linux Kubernetes control planes and bare-metal/VM worker nodes (`x86_64`/`arm64`), enabling cleaner GPU passthrough/slicing for AI inference, Android KVM emulator pools, and Wasm/container build farms.

## Concrete Relevance to `developing-today/code`

- **Homelab Threadripper + GPU Cluster (`fleet` / Talos / Cozystack)**: Kubernetes `1.36+` DRA prioritized lists, partitionable GPUs, `PreferSameNode` routing, and in-process `MutatingAdmissionPolicies` reduce operator overhead on bare-metal Talos/Cozystack clusters while enabling safe GPU sharing across agent and build workloads.
- **Storage Synergy**: Pairing `PreferSameNode` and `VolumeAttributesClass` with [Piraeus/LINSTOR](piraeus-v2-linstor-drbd9-quorum-tiebreaker.md) keeps both compute and block I/O node-local.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: Kubernetes `1.34` GA of DRA `v1`, `VolumeAttributesClass` Stable, `MutatingAdmissionPolicies` Beta, KEP-3015 `PreferSameNode`/`PreferSameZone`, and `1.36`/`1.37` DRA graduations (prioritized lists, partitionable devices, device taints, pod-group claims) are documented in official Kubernetes blog posts and Cisco's Dec 4, 2026 DRA reference.
- **Open / Speculative**: Exact `linstor-csi` support timeline for `VolumeAttributesClass` online IOPS/DRBD-replication tuning.

## Primary Citations

- [Kubernetes v1.34: Of Wind & Will Release Blog](https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/)
- [Kubernetes v1.34: DRA Has Graduated to GA](https://kubernetes.io/blog/2025/09/01/kubernetes-v1-34-dra-updates/)
- [Dynamic Resource Allocation (DRA) in Kubernetes 1.34–1.37 (Dec 4, 2026)](https://www.cisco.com/site/us/en/learn/topics/computing/dynamic-resource-allocation.html)
