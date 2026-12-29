---
slug: kubernetes-134-dra-gpu-sharing-for-comfy-and-fleet-runners
title: "Configuring Kubernetes 1.34+ DRA GPU Sharing & PreferSameNode for ComfyUI and Fleet Runners"
category: infra-and-databases
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-02-01"
related_items:
  - kubernetes-v134-dra-ga-kyaml-pod-level-resources-and-prefer-same-node-2026.md
---

# Configuring `Kubernetes 1.34+` `DRA` GPU Sharing & `PreferSameNode` for `ComfyUI` and `Fleet` Runners

## Executive Summary

`Kubernetes v1.34` (released September 2025) graduated **Dynamic Resource Allocation (`DRA`)** core APIs (`resource.k8s.io/v1`) to General Availability, enabled **Prioritized Lists** (`DRAPrioritizedList`) in Beta by default, introduced **Consumable Capacity** (`DRAConsumableCapacity`) in Alpha for fractional multi-pod device sharing, and paired them with **Pod-level resource budgets**, **`PreferSameNode`** traffic routing (`KEP-3015`), and **`KYAML`** (`KEP-5925`) ([Kubernetes v1.34 DRA Updates](https://kubernetes.io/blog/2025/09/01/kubernetes-v1-34-dra-updates/), [Kubernetes v1.34 DRA Docs](https://v1-34.docs.kubernetes.io/docs/concepts/scheduling-eviction/dynamic-resource-allocation/)).

For a homelab cluster running **Talos Linux**, **ComfyUI** headless GPU inference, and **`Fleet` CI runners**, DRA solves the long-standing rigidities of legacy Kubernetes device plugins (`nvidia.com/gpu: 1` all-or-nothing allocation). However, running NVIDIA's `k8s-dra-driver-gpu` on Talos requires explicit host path and **CDI** (`/var/cdi/static`, `/var/cdi/dynamic`) alignment, and **Consumable Capacity** only prevents scheduler over-commitment—it does not enforce hard CUDA VRAM hardware isolation unless backed by MIG, MPS, or strict process-level memory ceilings.

## History & Evolution

1. **Legacy Device Plugins (Kubernetes 1.10–1.30)**: Device plugins exposed GPUs as opaque integer counters (`nvidia.com/gpu`). Workloads could not filter GPUs by VRAM size, architecture, or NVLink topology, nor share a single GPU cleanly across namespaces without brittle time-slicing ConfigMaps.
2. **Structured Parameters & DRA Beta (Kubernetes 1.31–1.33)**: Kubernetes replaced early driver-side scheduling hooks with **Structured Parameters** (`ResourceSlice` published by drivers and evaluated directly in `kube-scheduler` via CEL expressions), dramatically reducing scheduling latency and removing out-of-tree scheduler webhooks.
3. **DRA v1 GA & Fractional Sharing (Kubernetes 1.34, Sep 2025)**: `DeviceClass`, `ResourceClaim`, `ResourceClaimTemplate`, and `ResourceSlice` graduated to `resource.k8s.io/v1` GA. Simultaneously, `DRAPrioritizedList` reached Beta (enabled by default), `DRAConsumableCapacity` landed in Alpha ([Kubernetes v1.34 Consumable Capacity Blog](https://kubernetes.io/blog/2025/09/18/kubernetes-v1-34-dra-consumable-capacity/)), and `resource.k8s.io/admin-access: "true"` added a namespace-label guard for privileged hardware inspection.

## Architecture & Scheduling Mechanics

### Core DRA Object Model (`resource.k8s.io/v1`)

DRA mirrors the `StorageClass` / `PersistentVolumeClaim` workflow:

- **`ResourceSlice`**: Published and continuously reconciled by the node-level DRA driver (`kubeletplugin`) to advertise available devices, attributes (architecture, driver version, UUID, PCIe bus), and capacities (e.g., VRAM in `Gi`). Manual edits to `ResourceSlice` objects are overwritten by the driver controller.
- **`DeviceClass`**: Cluster-scoped template defining CEL selectors (e.g., `device.driver == "gpu.nvidia.com" && device.attributes["gpu.nvidia.com"].memory.compareTo(quantity("16Gi")) >= 0`).
- **`ResourceClaim` / `ResourceClaimTemplate`**: Workload-scoped request referencing a `DeviceClass`. `kube-scheduler` matches claims against `ResourceSlices`, writes allocation results into `ResourceClaim.status`, and the kubelet invokes the driver over gRPC to generate **Container Device Interface (CDI)** specs injected into `containerd`.

### Prioritized Lists (Beta, Default-On in v1.34)

`DRAPrioritizedList` allows a single `ResourceClaimTemplate` (for example, a `ComfyUI` Flux/SDXL worker) to specify ordered fallback preferences (`firstAvailable`):

1. **Subrequest 1**: Request 1x `>=24Gi` VRAM GPU for full-precision diffusion with zero model offloading.
2. **Subrequest 2**: Fall back to 2x `12Gi` GPUs or a quantized `16Gi` card if the primary tier is saturated.

The scheduler selects the first satisfiable subrequest atomically without requiring separate Deployments per GPU SKU.

### Consumable Capacity (Alpha in v1.34)

Enabling `--feature-gates=DRAConsumableCapacity=true` across `kube-apiserver`, `kube-scheduler`, `kube-controller-manager`, and `kubelet` lets drivers advertise shareable `capacity` slices across multiple `ResourceClaims` or namespaces ([Kubernetes v1.34 Consumable Capacity Blog](https://kubernetes.io/blog/2025/09/18/kubernetes-v1-34-dra-consumable-capacity/)):

- **Accounting invariant**: `kube-scheduler` guarantees the sum of allocated capacity (e.g., `8Gi` for an embedding sidecar + `16Gi` for `ComfyUI`) never exceeds the device's advertised total capacity.
- **`DistinctAttribute` constraint**: Complements `MatchAttribute` by guaranteeing that multiple sub-allocations inside one claim land on physically distinct devices (critical for multi-GPU tensor parallelism or redundant NICs).

### Pod-Level Resources & `PreferSameNode` (`KEP-3015`)

- **Pod-Level Resource Budgets**: Setting CPU/memory requests and limits at the Pod level (taking precedence over individual container limits) lets `ComfyUI` init containers (model downloads from R2/NFS) and main Python inference containers share a single host RAM ceiling without over-provisioning both containers.
- **`PreferSameNode` Traffic Distribution**: Setting `trafficDistribution: PreferSameNode` on internal Services (such as a `ComfyUI` worker pool or local LLM/embedding cache) instructs `kube-proxy` / Cilium to route `Fleet` runner or gateway traffic to an endpoint on the same physical Threadripper/GPU node before crossing the homelab LAN, eliminating unnecessary East-West serialization latency.

## Talos Linux & DRA Driver Matrix

Running `DRA` on immutable **Talos Linux** nodes (`v1.11+` / `v1.13+`) introduces specific filesystem and CDI gotchas documented in upstream `kubernetes-sigs/dra-driver-nvidia-gpu` ([Issue #605](https://github.com/kubernetes-sigs/dra-driver-nvidia-gpu/issues/605)):

| Component                    | Upstream Default Assumption                                                         | Talos Linux Reality                                                                                                          | Required Remediation                                                                               |
| :--------------------------- | :---------------------------------------------------------------------------------- | :--------------------------------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------- |
| NVIDIA userspace binaries    | Single `nvidiaDriverRoot` containing `/bin/nvidia-smi` and `/lib/libnvidia-ml.so.1` | Split across `/usr/local/bin/nvidia-smi` and `/usr/local/glibc/usr/lib/libnvidia-ml.so.1` via system extensions              | Align `nvidiaDriverRoot` / search paths or use Talos-aware driver release rather than assuming `/` |
| CDI spec directories         | Hardcoded `/var/run/cdi` in older Helm templates                                    | Talos `containerd` expects `/var/cdi/static` and `/var/cdi/dynamic`                                                          | Patch `kubeletplugin` CDI volume mounts via Helm values or Kustomize post-renderer                 |
| Feature gates                | `DRAPrioritizedList` default-on; `DRAConsumableCapacity` default-off                | Configured declaratively in Talos `machineConfig` (`cluster.apiServer`, `scheduler`, `controllerManager`, `machine.kubelet`) | Keep `DRAConsumableCapacity` isolated to dev/lab clusters until Beta/GA                            |
| GPU Operator vs. Lightweight | Full NVIDIA GPU Operator                                                            | Talos uses immutable system extensions (`nvidia-open-gpu-kernel-modules-production`, `nvidia-container-toolkit-production`)  | Deploy standalone `k8s-dra-driver-gpu` Helm chart; avoid full GPU Operator daemonset bloat         |

## Fractional VRAM Policy & Failure Modes

1. **Scheduler Accounting Is Not Hardware Memory Enforcement**: `DRAConsumableCapacity` prevents `kube-scheduler` from over-booking logical VRAM budgets, but on consumer NVIDIA GPUs (RTX 3090/4090/5090 without hardware MIG), CUDA does not automatically cap a process at its claimed `12Gi` share. If `ComfyUI` spikes during VAE decode or high-res hires-fix, it can trigger `CUDA out of memory` in a co-located inference pod.
   - **Mitigation**: Combine DRA capacity claims with per-container `--reserve-vram` / `PYTORCH_CUDA_ALLOC_CONF=max_split_size_mb:256` flags, NVIDIA MPS (`CUDA_MPS_PINNED_DEVICE_MEM_LIMIT`), or dedicated exclusive `ResourceClaims` for heavy `ComfyUI` batch jobs while reserving fractional sharing strictly for bounded lightweight models (embeddings, Whisper, small VLMs).
2. **CDI Resolution Failure (`unresolvable CDI devices`)**: If `containerd` is not configured with `enable_cdi = true` or reads a different CDI path than the DRA `kubeletplugin` writes, pods stall in `CreateContainerError` even after successful scheduling ([Issue #605](https://github.com/kubernetes-sigs/dra-driver-nvidia-gpu/issues/605)).
3. **Alpha Feature Gate Drift on Upgrades**: Because `DRAConsumableCapacity` is Alpha in `v1.34`, upgrading Talos/Kubernetes across minor versions requires checking API schema changes and feature gate graduation before rolling control-plane nodes.
4. **Device Health Blind Spots**: Without enabling `ResourceHealthStatus` and a driver implementing the `DRAResourceHealth` gRPC service, a wedged GPU (`Xid` error) can remain schedulable in `ResourceSlice` until manual node drain ([Kubernetes v1.34 DRA Docs](https://v1-34.docs.kubernetes.io/docs/concepts/scheduling-eviction/dynamic-resource-allocation/)).

## Cross-Platform & Edge Implications

- **Heterogeneous Homelab & Edge Nodes**: `DeviceClass` CEL filters + `DRAPrioritizedList` let a single GitOps manifest target a mixed cluster (e.g., Threadripper RTX GPU nodes, Intel Arc / integrated GPU media nodes, and CPU-only ARM64 edge nodes) without maintaining per-node Helm overrides.
- **KYAML (`KEP-5925`) for GitOps**: Emitting `kubectl` output in `KYAML` (a strict, YAML-compatible subset avoiding the Norway Problem and ambiguous unquoted scalars) reduces diff noise when auditing generated `ResourceClaim` and `ResourceSlice` manifests in Git.

## Epistemic Status

| Category                         | Claims                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| :------------------------------- | :--------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Verified Facts**               | Kubernetes `v1.34` graduated DRA core APIs (`resource.k8s.io/v1`) to GA; `DRAPrioritizedList` is Beta and enabled by default in `v1.34`; `DRAConsumableCapacity` is Alpha in `v1.34` requiring `--feature-gates=DRAConsumableCapacity=true` on apiserver, scheduler, controller-manager, and kubelet, and introduces `DistinctAttribute`; Talos Linux places NVIDIA extension userspace files at `/usr/local/bin/nvidia-smi` and `/usr/local/glibc/usr/lib/libnvidia-ml.so.1` and uses `/var/cdi/static` and `/var/cdi/dynamic` for CDI. |
| **Vendor / Author Claims**       | Kubernetes SIG Node/Scheduling docs state that DRA `ConsumableCapacity` enables safe multi-pod device sharing when backed by a driver capable of per-process enforcement; community Talos users report lightweight standalone `k8s-dra-driver-gpu` works without the full NVIDIA GPU Operator once search paths and CDI mounts are patched.                                                                                                                                                                                              |
| **Speculation / Open Questions** | Exact release timeline for upstream `k8s-dra-driver-gpu` native Talos path detection without post-render patches; maturity of AMD ROCm DRA driver parity with `DRAConsumableCapacity` on Talos Linux extensions in late 2026/2027.                                                                                                                                                                                                                                                                                                       |

## Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Fleet`**: Primary consumer—`Fleet` CI runners and headless `ComfyUI` workers can share a single homelab GPU pool via `DeviceClass` CEL filters, `DRAPrioritizedList` fallback tiers, and `PreferSameNode` routing so build/inference jobs stay local to the node holding cached weights.
- **`Launchpad` & `Super`**: Can expose GPU pool utilization and `ResourceClaim.status.devices` health telemetry alongside job queues, allowing users to pick interactive vs. batch priority tiers backed by `ResourceClaimTemplate`.
- **`id`**: Enforces who may submit workloads into namespaces carrying `resource.k8s.io/admin-access: "true"`, preventing unprivileged tenants from inspecting raw GPU device state or adjacent workloads.
- **`Roc`**: Declarative cluster configuration validators or manifest generators written in Roc can emit strict `KYAML`-compliant `DeviceClass` and `ResourceClaimTemplate` specs without YAML scalar ambiguity.

## Related Catalog Entries

- [Kubernetes v1.34: DRA GA, KYAML, Pod-Level Resources & PreferSameNode (2026)](kubernetes-v134-dra-ga-kyaml-pod-level-resources-and-prefer-same-node-2026.md)

## Primary Citations

- [Kubernetes Blog — Kubernetes v1.34: DRA Updates (Sep 1, 2025)](https://kubernetes.io/blog/2025/09/01/kubernetes-v1-34-dra-updates/)
- [Kubernetes Blog — Kubernetes v1.34: DRA Consumable Capacity (Sep 18, 2025)](https://kubernetes.io/blog/2025/09/18/kubernetes-v1-34-dra-consumable-capacity/)
- [Kubernetes v1.34 Documentation — Dynamic Resource Allocation](https://v1-34.docs.kubernetes.io/docs/concepts/scheduling-eviction/dynamic-resource-allocation/)
- [kubernetes-sigs/dra-driver-nvidia-gpu Issue #605 — Recommended Installation Method on Talos Linux](https://github.com/kubernetes-sigs/dra-driver-nvidia-gpu/issues/605)
