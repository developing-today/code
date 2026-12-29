---
slug: kueue-dra-gpu-partitioning-homelab
title: "Kueue + Kubernetes 1.36/1.37 DRA Partitionable GPUs & Device Taints for Multi-Tenant Clusters"
category: software-tools
lane: databases-authz-infra
status: r2
last_researched_at: "2026-12-28"
next_refresh_at: "2027-02-01"
related_items:
  - kubernetes-134-to-137-dra-storage-admission-2026.md
---

# Kueue + Kubernetes 1.36/1.37 DRA Partitionable GPUs & Device Taints for Multi-Tenant Clusters

## Executive Summary

Pairing **Kueue** (Kubernetes-native job queueing, quota management, and Dominant Resource Share fair sharing) with **Kubernetes 1.36/1.37 Dynamic Resource Allocation (`DRA`)** turns a shared homelab or multi-tenant GPU cluster into an elastic accelerator pool capable of running interactive AI inference, agent sandboxes, and `Fleet` CI batch jobs on the same physical cards ([Kueue DRA Concepts](https://kueue.sigs.k8s.io/docs/concepts/dynamic_resource_allocation/), [Kubernetes v1.36 DRA Updates](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)).

By late 2026, Kubernetes `v1.36` graduated **Prioritized Lists** to Stable and promoted **Partitionable Devices**, **Extended Resource Support (`KEP-5004`)**, **Device Binding Conditions**, and **Resource Health Status** to Beta, while `v1.37` graduated **Device Taints & Tolerations** and **`DeviceTaintRule`** (including `effect: None` eviction dry-runs before `NoExecute`) to **Stable** ([Kubernetes Device Taints Docs](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/device-taints/)). Kueue integrates directly with these DRA primitives through `deviceClassMappings` supporting **device-count**, **counter-based**, and **capacity-based** quotas, plus formally cycle-free **Preemption-based Fair Sharing** ([Kueue Fair Sharing Docs](https://kueue.sigs.k8s.io/docs/concepts/fair_sharing/)).

## History & Evolution

1. **Kueue + Legacy Device Plugins (2023–2025)**: Early Kueue deployments tracked GPUs strictly as opaque integer extended resources (`nvidia.com/gpu: 1`). Multi-tenant sharing required static MIG pre-partitioning or node-level taints that stranded idle capacity.
2. **Kubernetes v1.34–v1.36 DRA Expansion (Aug 2025–May 2026)**: DRA `v1` hit GA in `v1.34`, and `v1.36` stabilized `PrioritizedList` while advancing `Partitionable devices`, `Extended resource support`, `Device taints`, `Binding conditions`, and `Resource health status` to Beta—plus Alpha `ResourceClaim` support for `PodGroups` ([Kubernetes v1.36 DRA Updates](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)).
3. **Kubernetes v1.37 Stable Device Taints & Kueue Capacity/Counter Quotas (Late 2026)**: `v1.37` locked `DRADeviceTaints` and `DRADeviceTaintRules` to Stable, and Kueue (Dec 2026 docs) unified `ResourceClaimTemplate` and `KEP-5004` extended-resource accounting without double-counting, adding `RequestPolicy`-aware capacity rounding to close quota-gaming loopholes ([Kueue DRA Concepts](https://kueue.sigs.k8s.io/docs/concepts/dynamic_resource_allocation/)).

## Architecture & Scheduling Mechanics

### Kueue DRA Quota Accounting Modes

Kueue tracks DRA devices inside `ClusterQueue` `coveredResources` via two admission paths—explicit `ResourceClaimTemplate` (`deviceClassMappings`) and legacy `resources.requests` backed by `DeviceClass.extendedResourceName` (`KEP-5004`, automatically deduplicated)—across three quota accounting modes ([Kueue DRA Setup](https://kueue.sigs.k8s.io/docs/tasks/manage/setup_dra/)):

| Accounting Mode            | What Kueue Charges                                                                              | Supported Allocation Modes                                             | Homelab / Multi-Tenant Use Case                                                             |
| :------------------------- | :---------------------------------------------------------------------------------------------- | :--------------------------------------------------------------------- | :------------------------------------------------------------------------------------------ |
| **Device count** (default) | `count` field from `ExactDeviceRequest` (default `1`)                                           | `ExactCount` only (`All` unsupported unless excluded or `adminAccess`) | Whole-GPU `ComfyUI` or LLM training jobs                                                    |
| **Counter-based**          | Device's `consumesCounters` (e.g., MIG slice / memory counter)                                  | Partitionable device slices                                            | Dynamic NVIDIA MIG carving without pre-reconfiguring nodes                                  |
| **Capacity-based**         | `capacity.requests` rounded via device `RequestPolicy` (`ValidValues` or `ValidRange` + `Step`) | Shareable consumable capacity                                          | Tracking `gpu.memory` (`800Gi` across 10x `80Gi` GPUs) or fractional `4Gi` inference shares |

Key Kueue DRA configuration invariants:

- **Anti-gaming rounding**: Kueue rounds `capacity.requests` using the device's `RequestPolicy` before admitting a `Workload`, preventing a pod from requesting `3.1Gi` of quota while `kube-scheduler` rounds up and allocates `4Gi` of actual device capacity.
- **No mixed counter + capacity mapping**: A single `DeviceClass` cannot appear in both a counter mapping and a capacity mapping simultaneously.
- **Companion exclusions (`excludeDeviceClassNames`)**: Lets admins exempt auxiliary classes (e.g., local NVMe scratch or monitoring handles) from quota while still validating that the `DeviceClass` exists and compiling CEL selectors.

### Preemption & Fair Sharing Mechanics

Answering Key Question 2: Kueue prevents starvation and preemption thrashing between interactive agent inference and low-priority batch jobs using two complementary mechanisms ([Kueue Fair Sharing Docs](https://kueue.sigs.k8s.io/docs/concepts/fair_sharing/)):

1. **Admission Fair Sharing**: Orders queued workloads by historical resource usage of their source `LocalQueue`, favoring quieter tenants over heavy recent consumers.
2. **Preemption-Based Fair Sharing (Dominant Resource Share, `DRS`)**: Inside a shared `Cohort`, interactive and batch `ClusterQueues` borrow idle GPU quota from each other. When an interactive inference workload arrives, Kueue evaluates `DRS` before and after admission:
   - Non-borrowing `ClusterQueues` (`DRS == 0`, operating strictly within their `nominalQuota`) are pruned from preemption candidates so guaranteed interactive capacity is never stolen by batch jobs.
   - **Formal anti-oscillation guarantee**: For flat cohorts, Kueue proves (`Lemma 1` / `Lemma 2`) that if Workload A preempts Workload B (`DRS_A_admitted < DRS_B_admitted`), Workload B cannot subsequently preempt Workload A—eliminating ping-pong eviction loops. (Note: Kueue docs explicitly flag that a cycle-freedom proof for deeply nested **hierarchical** cohorts remains an open theoretical item.)

### Device Taints & Safe Eviction Dry-Runs (`v1.37` Stable)

With `DRADeviceTaints` and `DRADeviceTaintRules` Stable in `v1.37` ([Kubernetes Device Taints Docs](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/device-taints/)):

- **Driver-managed health taints**: DRA drivers publish taints directly in `ResourceSlices` on hardware faults (`Xid` errors, thermal throttling), blocking new allocations or triggering `NoExecute` eviction.
- **Admin `DeviceTaintRule` dry-run workflow**: Admins can create a `DeviceTaintRule` with `effect: None` first; the API server reports exact blast radius (e.g., `3 published devices selected. 1 allocated device selected. 1 pod would be evicted in 1 namespace if the effect was NoExecute`) before switching `effect` to `NoExecute`.
- **Safety guard**: An omitted selector matches **zero** devices; cluster-wide tainting requires explicit `all: true`, and even `adminAccess` claims must explicitly tolerate taints.

## AMD & Consumer GPU Partitioning Matrix (Homelab Reality)

Answering Key Question 1: DRA **Partitionable Devices** (`v1.36` Beta) only carve hardware when the underlying GPU and DRA driver support dynamic partitioning:

| Hardware Class                                   | Hardware Partitioning Primitive                   | DRA Partitionable / Sharing Fit                                                                    | Homelab Threadripper Practicality                                                                       |
| :----------------------------------------------- | :------------------------------------------------ | :------------------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------------------------------ |
| **NVIDIA Data Center (A100/H100/B200)**          | Hardware MIG (isolated SMs + VRAM + L2)           | Full `Partitionable devices` + Kueue counter-based quota                                           | Overkill/cost-prohibitive for homelab                                                                   |
| **NVIDIA Consumer (RTX 3090/4090/5090)**         | No MIG; software **MPS** + time-slicing only      | Kueue **capacity-based** quota (`gpu.memory`) + MPS memory limits, or exclusive device-count quota | Primary homelab pattern; pair with MPS/PyTorch caps to prevent OOM                                      |
| **AMD Data Center (Instinct MI300X/MI325X)**     | SR-IOV / spatial partitioning (`CPX`/`SPX`/`DPX`) | Partitionable DRA via ROCm device modes                                                            | Enterprise only                                                                                         |
| **AMD Consumer (Radeon RX 7900 XTX / RDNA 3–4)** | No hardware MIG/SR-IOV partitioning               | Exclusive `device-count` DRA claims or coarse time-slicing; no hard VRAM isolation                 | Best managed via Kueue exclusive preemption (`nominalQuota` + borrowing) rather than fractional sharing |

## Trade-Offs & Failure Modes

1. **Kueue Feasibility vs. Scheduler Race**: Enabling `KueueDRADeviceFeasibility` checks `ResourceSlice` availability at admission time, but if external non-Kueue pods bypass `LocalQueues` and claim GPUs directly, Kueue's admitted `Workload` can stall in `Pending` at `kube-scheduler`. Enforce a `MutatingAdmissionPolicy` or RBAC rule requiring all GPU workloads to enter via Kueue `LocalQueues`.
2. **Quota Admission Without Soft-Eviction Checkpointing**: Preempting a long-running `ComfyUI` batch render or fine-tune via Kueue `FairSharing` kills the pod unless the workload handles `SIGTERM` and checkpoints intermediate outputs to R2/NFS.
3. **Hierarchical Cohort Preemption Cycles**: Until Kueue's hierarchical cycle-freedom proof is finalized, keep homelab/team cohorts **flat** (one `Cohort` with 2–3 `ClusterQueues`: `interactive-agents`, `comfy-batch`, `fleet-ci`).
4. **`DeviceTaintRule` Dry-Run Snapshot Staleness**: `effect: None` status messages are computed once at creation and do not auto-refresh; recreate the rule before flipping to `NoExecute` on busy clusters.

## Cross-Platform & Edge Implications

- **Multi-Cluster Bursting (`MultiKueue`)**: Because Kueue evaluates DRA device feasibility on the **worker cluster** where topology is assigned rather than the manager cluster ([Kueue DRA Concepts](https://kueue.sigs.k8s.io/docs/concepts/dynamic_resource_allocation/)), a lightweight control plane can queue jobs locally and burst overflow GPU workloads from a homelab Threadripper node to cloud spot GPU clusters transparently.
- **Heterogeneous Node Pools**: Combining `PrioritizedList` (Stable in `v1.36`) with Kueue `ResourceFlavors` lets one `Job` manifest prefer local homelab RTX cards and fall back to cloud GPUs or CPU-only ARM64 runners when local queues saturate.

## Epistemic Status

| Category                         | Claims                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                 |
| :------------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Verified Facts**               | Kubernetes `v1.36` graduated `PrioritizedList` to Stable and moved `Extended resource support`, `Partitionable devices`, `Device taints`, `Binding conditions`, and `Resource health status` to Beta; Kubernetes `v1.37` graduated `DRADeviceTaints` and `DRADeviceTaintRules` (including `effect: None` dry-run reporting) to Stable; Kueue supports `ResourceClaimTemplate` and `KEP-5004` extended-resource DRA paths across device-count, counter-based, and `RequestPolicy`-rounded capacity-based quotas; Kueue's flat-cohort `DRS` preemption is proven cycle-free while hierarchical cycle-freedom remains an open limitation. |
| **Vendor / Author Claims**       | Kueue maintainers state that `KueueDRADeviceFeasibility` + `RequestPolicy` rounding prevents quota gaming and aligns admission with `kube-scheduler` allocation; Cisco and Kubernetes SIG Scheduling describe `v1.34–v1.37` DRA as replacing legacy device plugins for multi-tenant accelerator pools.                                                                                                                                                                                                                                                                                                                                 |
| **Speculation / Open Questions** | Whether AMD consumer RDNA 4/5 Linux drivers (`amdgpu`) will ever expose hardware-enforced VRAM partitioning to upstream DRA drivers; exact `PodGroup` + `ResourceClaim` graduation timeline (`v1.36` Alpha) for gang-scheduled multi-node inference.                                                                                                                                                                                                                                                                                                                                                                                   |

## Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Fleet`**: Direct backbone for homelab GPU CI and agent workers—configure a flat Kueue `Cohort` with `interactive-agents` (guaranteed `nominalQuota`), `comfy-batch` (borrowable), and `fleet-ci` (preemptible) so interactive sessions preempt batch jobs cleanly without oscillation.
- **`id`**: Maps user/agent identities and namespaces to specific `LocalQueues`, enforcing fair-sharing weights and preventing unauthenticated workloads from bypassing Kueue or tolerating maintenance `DeviceTaintRules`.
- **`Launchpad` & `Super`**: Can surface live `Workload.status.admission` queue position, `ResourceClaim` health status (`v1.36` Beta), and estimated preemption wait times in user-facing dashboards.
- **`Roc`**: Cluster policy lint tools written in Roc can statically verify that every `ClusterQueue` `coveredResources` entry matches a `deviceClassMappings` entry and never mixes counter and capacity mappings on the same `DeviceClass`.

## Related Catalog Entries

- [Kubernetes 1.34–1.37 (2025–2026): Dynamic Resource Allocation (DRA), `VolumeAttributesClass`, and CEL Admission](kubernetes-134-to-137-dra-storage-admission-2026.md)

## Primary Citations

- [Kueue Docs — Dynamic Resource Allocation Concepts (Dec 15, 2026)](https://kueue.sigs.k8s.io/docs/concepts/dynamic_resource_allocation/)
- [Kueue Docs — Set Up Dynamic Resource Allocation](https://kueue.sigs.k8s.io/docs/tasks/manage/setup_dra/)
- [Kueue Docs — Fair Sharing & Preemption Proof](https://kueue.sigs.k8s.io/docs/concepts/fair_sharing/)
- [Kubernetes Blog — Kubernetes v1.36: DRA Updates (May 7, 2026)](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)
- [Kubernetes Docs — DRA Device Taints and Tolerations (v1.37 Stable, Nov 11, 2026)](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/device-taints/)
- [Cisco — Dynamic Resource Allocation (DRA) in Kubernetes 1.34–1.37 (Dec 4, 2026)](https://www.cisco.com/site/us/en/learn/topics/computing/dynamic-resource-allocation.html)
