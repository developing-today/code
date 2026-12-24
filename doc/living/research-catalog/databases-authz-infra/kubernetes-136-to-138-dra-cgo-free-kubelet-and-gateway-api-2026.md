# Kubernetes 1.36 to 1.38 (2026 Refresh): Workload-Aware Scheduling Core, DRA Evolution, Fine-Grained Kubelet AuthZ & Scale-to-Zero HPA

- **Slug**: `kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b054`
- **Status**: `r2` (deep-dive refresh)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Kubernetes 1.35 (Timbernetes, 2025-2026): In-Place Pod Resize, Gang Scheduling & Ingress-NGINX Phaseout](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md)
  - [Talos Linux v1.14–v1.15.0 (Talos Hypervisor & CRI TPM Lock) & Sidero Omni 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
  - [Cilium 1.20 Gateway API & Tetragon 1.8 on Talos Homelab](./cilium-120-gateway-api-and-tetragon-18-on-talos-homelab.md)
  - [Starter: Kubernetes 1.38 DRA Preemption & Scale-to-Zero GPU Workloads on Talos 1.15](./kubernetes-138-dra-preemption-and-scale-to-zero-gpu-workloads-starter.md)

## Executive Summary

Across **Kubernetes `v1.36` (*ハル / Haru*, April 22, 2026)**, **`v1.37` (*Garhwal*, August 26, 2026)**, and **`v1.38` (*The Lotus of the Heart*, December 16, 2026)** — the exact version shipped inside Talos Linux `v1.15.0` — Kubernetes matured from single-pod scheduling into a **workload-aware, accelerator-native, least-privilege control plane** ([Kubernetes v1.36 Release](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/), [Kubernetes v1.37 Release](https://kubernetes.io/blog/2026/08/26/kubernetes-v1-37-release/), [Kubernetes v1.38 Release](https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/), [Kubernetes v1.38 WAS Core Beta](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/)):

- **Workload-Aware Scheduling (WAS) Core Reaches Beta (`v1.38`)**: Gang scheduling, workload-aware preemption, **Topology-Aware Workload Scheduling (TAS)**, and `CompositePodGroup` (`scheduling.k8s.io/v1beta1`) are all Beta in `v1.38`, alongside Alpha `Deployment` integration (`WorkloadWithDeployment`).
- **Dynamic Resource Allocation (DRA) Ecosystem (`v1.35`–`v1.38`)**: Core DRA is locked Stable since `v1.35`; `v1.36` graduated **Prioritized List** to Stable and **Partitionable Devices (MIG)**, **Device Taints**, **Device Binding Conditions**, **Extended Resource bridge**, and **Resource Health Status** (`allocatedResourcesStatus`) to Beta; `v1.38` adds Alpha **DRA preemption** (`DRAPreemption`) ([DRA Concepts](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/), [DRA 1.36 Updates](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)).
- **Security & Control-Plane Resilience**: `v1.36` stabilized **Fine-Grained Kubelet API Authorization** (`KEP #2862`), `v1.37` stabilized **Resilient WatchCache Initialization** (`KEP #4568`), promoted **Manifest-Based Admission Control** (`staticManifestsDir`, `KEP #5793`) and **HPA Scale-to-Zero** (`spec.minReplicas: 0`, `KEP #2021`) to Beta, and `v1.38` stabilized **`kuberc`** (`kubectl.config.k8s.io/v1`, `KEP-3104`) while introducing Alpha **OCI-registry seccomp profiles** (`SecurityProfileOCI`) and **per-Pod PID limits**.

## Release Progression (`v1.36` -> `v1.38`, Verified)

| Release | Date & Theme | Headline Stable / Beta / Alpha Features | Deprecations & Upgrade Notes |
| --- | --- | --- | --- |
| **`v1.36`** | Apr 22, 2026 (*ハル / Haru*; `1.36.8` Dec 8, 2026; EOL June 28, 2027) | **Stable**: Fine-grained kubelet API authz (`KEP #2862`), DRA Prioritized List. **Beta**: Resource health status (`KEP #4680`), DRA Partitionable Devices, Device Taints, Binding Conditions, Extended Resource bridge. **Alpha**: WAS `Workload` + `PodGroup` atomic scheduling. | `kuberc` `name` alias deprecated in favor of `command` ([K8s 1.36](https://kubernetes.io/releases/1.36/), [1.36 Blog](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/)). |
| **`v1.37`** | Aug 26, 2026 (*Garhwal*) | **Stable**: Resilient WatchCache Initialization (`KEP #4568`, HTTP 429 + `Retry-After` to shield etcd). **Beta**: HPA scale-to-zero (`spec.minReplicas: 0` on object/external metrics, `KEP #2021`), Manifest-based admission control (`staticManifestsDir`, `KEP #5793`), gang scheduling + workload-aware preemption. | `ExcludeAdmissionWebhookVirtualResources` enabled by default (`TokenReview`, `SubjectAccessReview`, etc. no longer sent to webhooks) ([1.37 Blog](https://kubernetes.io/blog/2026/08/26/kubernetes-v1-37-release/)). |
| **`v1.38`** | Dec 16, 2026 (*The Lotus of the Heart*) | **Stable**: `kuberc` (`kubectl.config.k8s.io/v1`, `KEP-3104`). **Beta**: Full WAS core (Topology-Aware Scheduling, `CompositePodGroup`, `workloadbuilder`), volume file UID ownership (`AtomicWriteVolumeUserFields`). **Alpha**: DRA preemption (`DRAPreemption`), `Deployment` WAS (`WorkloadWithDeployment`), OCI seccomp profiles (`SecurityProfileOCI`), per-Pod PID limits. | Removed `KUBECTL_REMOTE_COMMAND_WEBSOCKETS` & `KUBECTL_PORT_FORWARD_WEBSOCKETS` (`KEP-4006`); dropped `name` from `kuberc` v1; `cgroup v1` removal still pending (`KEP-5573`, requires `failCgroupV1: false`) ([1.38 Sneak Peek](https://kubernetes.io/blog/2026/11/23/kubernetes-v1-38-sneak-peek/), [K8s Blog](https://kubernetes.io/blog/)). |

## Design Trade-Offs & Failure Modes

- **DRA vs. Legacy Device Plugins**: DRA replaces rigid integer-count device plugins with `ResourceSlice` + `ResourceClaim` + CDI attachment, enabling GPU partitioning, heterogeneous fallback lists (e.g., H100 -> A100 or homelab discrete GPU -> iGPU), and device taints. However, **DRA preemption** is still Alpha in `v1.38`, so mixed high-priority inference + low-priority batch GPU workloads still need careful priority-class testing before enabling `DRAPreemption`.
- **HPA Scale-to-Zero Constraint**: `spec.minReplicas: 0` (`KEP #2021`) works **only** with object or external metrics (e.g., NATS JetStream queue depth or HTTP gateway request queue), never CPU/memory metrics — because zero Pods emit zero CPU/memory telemetry.
- **API Server HTTP 429 Handling**: With `WatchCacheInitializationPostStartHook` locked Stable in `v1.37`, custom Fleet/Launchpad operators must handle HTTP `429 Too Many Requests` with `Retry-After` and exponential backoff during control-plane restarts.
- **Manifest-Based Admission (`staticManifestsDir`)**: Enforcing CEL admission policies from disk guarantees guardrails stay active even during etcd outages, and prevents compromised cluster-admin API calls from deleting the admission policy itself — a natural fit for immutable **Talos Linux** control planes.

## Relevance to `developing-today/code` (Talos `1.15`, Fleet, Homelab GPU & ComfyUI)

1. **Direct Alignment with Talos `v1.15.0`**: Talos `1.15.0` ships Kubernetes `1.38.0`, unlocking Beta **HPA scale-to-zero** (ideal for scaling ComfyUI / LLM inference pods down to 0 when homelab queues are empty), **DRA Partitionable Devices + Device Taints + Resource Health Status** for homelab GPUs, and **Fine-Grained Kubelet AuthZ** (dropping broad `nodes/proxy` from metrics scrapers).
2. **OCI Seccomp Profiles (`SecurityProfileOCI`)**: Pulling seccomp profiles from OCI registries instead of baking host-local JSON files onto immutable Talos nodes cleans up workload sandboxing for untrusted code execution or game/agent sandboxes.
3. **CLI & CI Hygiene**: Audit scripts/CI for removed `KUBECTL_*_WEBSOCKETS` env vars and migrate any `kuberc` allowlists from `name` to `command`.

## Primary Citations

1. [Kubernetes v1.36: ハル (Haru) Release Blog (Apr 22, 2026)](https://kubernetes.io/blog/2026/04/22/kubernetes-v1-36-release/) — Fine-grained kubelet authz (`KEP #2862`), resource health status (`KEP #4680`), Alpha WAS.
2. [Kubernetes v1.36 Release Overview](https://kubernetes.io/releases/1.36/) — `1.36.8` patch date (Dec 8, 2026) and EOL schedule.
3. [Kubernetes v1.36: More Drivers, New Features, and the Next Era of DRA (May 7, 2026)](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/) — Prioritized list (Stable), Partitionable devices, Device taints, Binding conditions, Extended resource bridge.
4. [Kubernetes v1.37: Garhwal Release Blog (Aug 26, 2026)](https://kubernetes.io/blog/2026/08/26/kubernetes-v1-37-release/) — Resilient WatchCache (`KEP #4568`), HPA scale-to-zero (`KEP #2021`), Manifest-based admission (`KEP #5793`).
5. [Kubernetes v1.38: The Lotus of the Heart (Dec 16, 2026)](https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/) & [Kubernetes v1.38: Workload-Aware Scheduling Core Is Now Beta (Dec 17, 2026)](https://kubernetes.io/blog/2026/12/17/kubernetes-v1-38-workload-aware-scheduling/) — TAS, `CompositePodGroup`, `workloadbuilder`, `WorkloadWithDeployment`.
6. [Kubernetes v1.38 Sneak Peek (Nov 23, 2026)](https://kubernetes.io/blog/2026/11/23/kubernetes-v1-38-sneak-peek/) & [Dynamic Resource Allocation Docs (Nov 23, 2026)](https://kubernetes.io/docs/concepts/resource-management/dynamic-resource-allocation/) — `kuberc` v1, WebSocket env var removals, `ExcludeAdmissionWebhookVirtualResources`, Alpha `DRAPreemption`.
7. [Kubernetes Blog (Dec 2026)](https://kubernetes.io/blog/) — Per-Pod PID limits (Alpha), OCI seccomp profiles (`SecurityProfileOCI`, Alpha), `AtomicWriteVolumeUserFields` (Beta).
