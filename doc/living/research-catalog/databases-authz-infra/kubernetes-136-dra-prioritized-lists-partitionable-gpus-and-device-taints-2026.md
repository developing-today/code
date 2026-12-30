# Kubernetes v1.36 Dynamic Resource Allocation (DRA): Prioritized Lists, Partitionable GPUs, Device Taints & Workload Claims (2026)

- **Slug**: `kubernetes-136-dra-prioritized-lists-partitionable-gpus-and-device-taints-2026`
- **Category**: Kubernetes Scheduling, GPU/Accelerator Partitioning & Infrastructure
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r2` (complete)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Related Items**:
  - [Kubernetes v1.36 DRA Partitionable GPUs & Device Taints on Talos Homelab Starter](./kubernetes-136-dra-partitionable-gpus-and-device-taints-on-talos-starter.md)
  - [Kubernetes 1.36–1.38 DRA, cgo-Free Kubelet & Gateway API (2026)](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)
  - [Kubernetes 1.38 DRA Preemption & Scale-to-Zero GPU Workloads Starter](./kubernetes-138-dra-preemption-and-scale-to-zero-gpu-workloads-starter.md)
- **Tracking**: `Refs #20785`

## 1. Executive Summary

Released in **spring 2026** (detailed by the Kubernetes DRA team on **May 7, 2026**), **Kubernetes v1.36** represents the inflection point where **Dynamic Resource Allocation (DRA)** moves from an early accelerator API into a full replacement for legacy device plugins ([Kubernetes v1.36 DRA Updates — May 7, 2026](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)). **Prioritized Lists** graduated to **Stable**, five operational primitives—**Extended Resource Support**, **Partitionable Devices**, **Device Taints**, **Device Binding Conditions**, and **Resource Health Status**—graduated to **Beta**, and **ResourceClaim support for workloads (`PodGroups`)** landed in **Alpha** to remove per-claim Pod sharing limits on large AI/ML jobs.

## 2. Feature Matrix & Operational Mechanics

| DRA Feature (v1.36)                       | Graduation | Mechanism & Problem Solved                                                                                                                                       |
| ----------------------------------------- | ---------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Prioritized List**                      | **Stable** | Lets Pods express ordered hardware fallbacks (e.g., H100 → A100) evaluated natively by `kube-scheduler` instead of hardcoding a single GPU SKU                   |
| **Extended Resource Support**             | **Beta**   | Bridges legacy Pod `resources.limits` extended-resource requests onto DRA drivers so cluster operators can migrate infrastructure before rewriting app manifests |
| **Partitionable Devices**                 | **Beta**   | Dynamically carves physical accelerators into logical slices (such as NVIDIA MIG instances) on demand to pack multiple Pods safely onto one GPU                  |
| **Device Taints & Tolerations**           | **Beta**   | Taints individual faulty or team-reserved accelerators _without_ tainting the entire Kubernetes Node—preventing healthy sibling GPUs from being stranded         |
| **Device Binding Conditions**             | **Beta**   | Delays committing a Pod to a Node until external/attachable resources (e.g., FPGAs, fabric-attached GPUs) report ready, avoiding premature scheduling failures   |
| **Resource Health Status**                | **Beta**   | Surfaces human-readable device failure/degradation messages directly in `Pod.status` for controllers and operators                                               |
| **Workload `ResourceClaim` (`PodGroup`)** | **Alpha**  | Associates `ResourceClaims` / `ResourceClaimTemplates` with `PodGroups` to eliminate per-claim Pod count bottlenecks for gang-scheduled AI/ML workloads          |

## 3. Failure Modes & Trade-Offs

- **Driver Ecosystem Lag**: Partitionable devices and health reporting depend on vendor DRA drivers implementing the v1.36 Beta contracts; mixed clusters with legacy device plugins should use **Extended Resource Support** as a transitional bridge rather than a flag-day cutover.
- **Alpha Feature Gate Caution**: `PodGroup` workload claims remain behind disabled-by-default Alpha feature gates in v1.36—avoid relying on them in production Talos clusters until Beta graduation.

## 4. Concrete Relevance to `developing-today/code`

- **Homelab Threadripper & `fleet` GPU Sharing**: **Partitionable devices** + **Device taints** let a multi-GPU Talos/Kubernetes homelab node isolate a flaky or ComfyUI-dedicated GPU via a device taint while keeping other GPUs schedulable, and **Prioritized lists** allow inference/build pods to gracefully fall back across heterogeneous GPUs.
- **Operational Visibility**: Surfacing **Resource health status** in Pod status simplifies automated remediation in `fleet` controllers without scraping node-level driver logs.

## 5. Primary Citations

- [Kubernetes v1.36: More Drivers, New Features, and the Next Era of DRA (Kubernetes Blog, May 7, 2026)](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)
