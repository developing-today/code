---
slug: kubernetes-v134-dra-ga-kyaml-pod-level-resources-and-prefer-same-node-2026
title: "Kubernetes v1.34+ (Sep 2025 – 2026): Dynamic Resource Allocation (DRA v1) GA for GPU Sharing, KYAML, Pod-Level Resources, PreferSameNode & Ordered Namespace Deletion"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-22"
next_refresh_at: "2027-03-22"
related_items:
  - kubernetes-134-dra-gpu-sharing-for-comfy-and-fleet-runners.md
  - talos-linux-v112-to-v114-immutable-k8s-os-2026-tpm-pcrs-image-cache-serve-and-atomic-ab-upgrades-2026.md
---

# `Kubernetes v1.34+` (Sep 2025 – 2026): Dynamic Resource Allocation (`DRA` `v1`) GA for GPU Sharing, `KYAML`, Pod-Level Resources, `PreferSameNode` & Ordered Namespace Deletion

## Summary

**`Kubernetes v1.34`** (Sep 2025, baseline for 2026 `Talos`/`GKE` clusters) graduated **Dynamic Resource Allocation (`DRA` `v1`) to GA** (enabled by default), modernizing how clusters select, configure, and share **GPUs, TPUs, FPGAs, and NICs**—alongside beta `DRA` capabilities for **Prioritized Lists** (1 high-end GPU vs. 2 mid-tier GPUs), **Consumable Capacity** (fractional multi-pod device sharing), **Binding Conditions**, and **`resource.k8s.io/admin-access: "true"`** privilege guards. The same release introduced **`KYAML`** (`KEP-5925`), **Pod-level resource budgets** (beta on-by-default), **`PreferSameNode` / `PreferSameZone`** service routing (`KEP-3015`), and **Ordered Namespace Deletion** (GA).

## Architecture & Evolution

- **Dynamic Resource Allocation (`DRA` `v1` GA)**:
  - Replaces rigid integer device-plugin counters (`nvidia.com/gpu: 1`) with structured `ResourceClaim` / `ResourceClaimTemplate` objects and kubelet `PodResources` reporting.
  - **Prioritized Lists & Consumable Capacity**: Workloads can express ordered hardware preferences and safely share physical GPU memory/compute across independent pods without static MIG partitions.
  - **Extended Resource Mapping & Admin-Access Guard**: Admins can expose DRA-backed devices under familiar extended-resource syntax while restricting `adminAccess: true` claims strictly to namespaces labeled `resource.k8s.io/admin-access: "true"`.
- **Day-2 Security & Config Hygiene**:
  - **`KYAML` (`KUBECTL_KYAML=true` / `-o kyaml`, `KEP-5925`)**: A strict, parser-compatible YAML subset eliminating whitespace ambiguity and the "Norway Bug" (`NO` -> `false`) in Helm/GitOps manifests.
  - **Ordered Namespace Deletion (GA)**: Terminates Pods _before_ deleting `NetworkPolicy` objects during namespace teardown, closing a classic exposure window.
  - **`PreferSameNode` (`KEP-3015`)**: Explicitly keeps latency-sensitive service traffic (node-local DNS, caches, `LINSTOR`/`NATS` leaf nodes) on the local host.

## Design Trade-Offs & Failure Modes

- **Driver Ecosystem Alignment**: `DRA` `v1` requires vendor DRA drivers (e.g., NVIDIA/AMD DRA drivers) rather than legacy Kubernetes device plugins; verify driver compatibility with `Talos Linux` system extensions before migrating GPU pools.
- **Pod-Level vs. Container-Level Precedence**: When both pod-level and container-level resource limits are specified, pod-level budgets take precedence—audit Helm charts when enabling pod-level limits.

## Cross-Platform, Wasm & Android Implications

- Runs across bare-metal `Talos Linux` Threadripper clusters (`x86_64`/`arm64`) and GKE, enabling fractional GPU scheduling for `ComfyUI` / inference pods alongside `Fleet` CI runners.

## Concrete Relevance to `developing-today/code`

- **GPU Scheduling for `ComfyUI` & `Fleet`**: Design **[a `Kubernetes 1.34+` `DRA` GPU-sharing & `PreferSameNode` profile for `ComfyUI` and `Fleet` runners](kubernetes-134-dra-gpu-sharing-for-comfy-and-fleet-runners.md)**.

## Fact vs. Vendor Claim vs. Speculation

- **Verified Facts**: `Kubernetes v1.34` `DRA` `v1` GA (enabled by default), beta `DRA` features (`resource.k8s.io/admin-access: "true"`, Prioritized list, Extended resource mapping, Consumable capacity, Binding conditions, kubelet `PodResources` API), `KYAML` (`KEP-5925`, `KUBECTL_KYAML=true`), Pod-level resource requests/limits (beta on-by-default), `PreferSameNode`/`PreferSameZone` (`KEP-3015`), and Ordered Namespace Deletion (GA) are verified directly from `kubernetes.io/blog/2025/09/01/kubernetes-v1-34-dra-updates/` and `opensource.googleblog.com/2025/09/`.

## Primary Citations

- [Kubernetes Official Blog — `Kubernetes v1.34`: `DRA` Has Graduated to GA (Sep 1, 2025)](https://kubernetes.io/blog/2025/09/01/kubernetes-v1-34-dra-updates/)
- [Google Open Source Blog — `Kubernetes 1.34` Highlights (`DRA` GA, `KYAML`, Pod-Level Resources, `PreferSameNode`, Ordered Namespace Deletion, Sep 24, 2025)](https://opensource.googleblog.com/2025/09/)
