# Kubernetes 1.38 DRA Preemption & Scale-to-Zero GPU Workloads on Talos 1.15

- **Slug**: `kubernetes-138-dra-preemption-and-scale-to-zero-gpu-workloads`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b054` (promoted `r1` → `r2` via `am-catalog-promotion`)
- **Status**: `r2` (Deep Architecture & Operational Runbook)
- **Last Researched**: `2026-12-25`
- **Next Refresh**: `2027-06-25`
- **Tracking**: `Refs #20785`
- **Parent / Related Deep-Dives**:
  - [Kubernetes 1.36 to 1.38 (2026 Refresh): Workload-Aware Scheduling Core, DRA Evolution, Fine-Grained Kubelet AuthZ & Scale-to-Zero HPA](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)
  - [Talos Linux v1.14–v1.15.0 (Talos Hypervisor & CRI TPM Lock) & Sidero Omni 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
  - [Cilium 1.20 Gateway API & Tetragon 1.8 on Talos Homelab](./cilium-120-gateway-api-and-tetragon-18-on-talos-homelab.md)

## 1. Executive Summary

**Kubernetes `v1.38`** (_The Lotus of the Heart_, released December 16, 2026 and shipped inside **Talos Linux `v1.15.0`**) converges three features that transform homelab and `Fleet` GPU clusters from static, power-hungry reservations into **elastic, preemptible, policy-hardened accelerator pools** ([Kubernetes v1.38 Release](https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/), [Kubernetes 1.36–1.38 Refresh](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)):

1. **HPA Scale-to-Zero (`KEP #2021`, Beta on by default since `v1.37`)**: Native `autoscaling/v2` `HorizontalPodAutoscaler` supports `spec.minReplicas: 0` when driven by `Object` or `External` metrics—eliminating the mandatory KEDA operator dependency for simple queue-driven ComfyUI and LLM inference scale-to-zero ([EKS 1.37 Upgrade Guide — HPA Scale-to-Zero & DRA Taints](https://www.thecloudchef.io/2026/10/eks-137-upgrade-guide-hpa-scale-to-zero.html)).
2. **DRA Partitionable Devices, Device Taints & Alpha DRA Preemption (`DRAPreemption`)**: Allows interactive ComfyUI / LLM sessions to share or preempt lower-priority batch GPU jobs cleanly on Talos `v1.15` using NVIDIA's Talos-aware `nvidia-dra-driver-gpu` packaging ([NVIDIA AICR — Talos Integration](https://docs.nvidia.com/aicr/integrator-guide/talos-integration), [Kubernetes v1.36 DRA Updates](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)).
3. **Manifest-Based Admission Control (`staticManifestsDir`, `KEP #5793`, Beta since `v1.37`)**: Loads baseline `ValidatingAdmissionPolicy` (CEL) guardrails directly from control-plane disk manifests—keeping security policies enforced even during bootstrap or etcd maintenance.

## 2. HPA Scale-to-Zero (`KEP #2021`) for Homelab ComfyUI & LLM Inference

### 2.1 Why `Object`/`External` Metrics Are Mandatory

Native CPU/memory `Resource` metrics cannot scale a workload from `0 → 1` because zero running pods emit zero per-pod utilization ([EKS 1.37 Upgrade Guide](https://www.thecloudchef.io/2026/10/eks-137-upgrade-guide-hpa-scale-to-zero.html)). On Kubernetes `1.38`, `spec.minReplicas: 0` requires an **external signal that exists while the GPU pod is scaled to zero**:

| Metric Source                                  | Signal Exposed to `external.metrics.k8s.io`                        | Cold-Start Wake Path                                                                    | Best Fit                                                                         |
| :--------------------------------------------- | :----------------------------------------------------------------- | :-------------------------------------------------------------------------------------- | :------------------------------------------------------------------------------- |
| **NATS JetStream Pending Count**               | `nats_jetstream_consumer_num_pending` (via Prometheus Adapter)     | Producer enqueues ComfyUI/batch job → HPA scales `0 → 1` → worker drains queue          | Async ComfyUI renders, video/image batch pipelines, offline embeddings           |
| **Cilium / Envoy Gateway Queue / Pending RPS** | `envoy_cluster_upstream_rq_pending_active` (or request-hold proxy) | Interactive HTTP request arrives → proxy buffers during cold start → HPA scales `0 → 1` | Interactive LLM chat (`vLLM`/`llama.cpp`) where client tolerates 15–45 s warm-up |

### 2.2 Avoiding HPA Flapping & Cold-Start Thrash

Standard HPA polls every `15 s` and can take `30–60 s` to observe metric changes and schedule a GPU pod ([ScaleOps — Kubernetes HPA Best Practices](https://scaleops.com/blog/kubernetes-hpa/)). For heavy LLM/ComfyUI weights (4–40 GB VRAM load), aggressive scale-down causes repeated 30-second reload penalties. Always configure asymmetric stabilization windows:

```yaml
apiVersion: autoscaling/v2
kind: HorizontalPodAutoscaler
metadata:
  name: comfyui-gpu-worker
spec:
  scaleTargetRef:
    apiVersion: apps/v1
    kind: Deployment
    name: comfyui-gpu-worker
  minReplicas: 0
  maxReplicas: 2
  metrics:
    - type: External
      external:
        metric:
          name: nats_jetstream_consumer_num_pending
          selector:
            matchLabels:
              stream: comfyui_jobs
        target:
          type: AverageValue
          averageValue: "1"
  behavior:
    scaleUp:
      stabilizationWindowSeconds: 0
    scaleDown:
      stabilizationWindowSeconds: 600 # Keep GPU warm 10 min after queue empties
```

## 3. DRA Partitionable Devices, Device Taints & Preemption on Talos `1.15`

### 3.1 Talos Linux `1.15` Specifics for `nvidia-dra-driver-gpu`

Talos Linux is an immutable, API-driven OS with **no systemd D-Bus, no `/run/systemd`, and strict Pod Security Standards (PSA)** by default. NVIDIA's official AI Cluster Runtime (AICR) Talos integration documents the exact requirements for running **`nvidia-dra-driver-gpu`** on Talos ([NVIDIA AICR — Talos Integration](https://docs.nvidia.com/aicr/integrator-guide/talos-integration)):

- **Dedicated Privileged Namespace**: Install `nvidia-dra-driver-gpu` into a dedicated namespace (e.g., `privileged-nvidia-dra-driver-gpu`) labeled with `pod-security.kubernetes.io/enforce: privileged`, `audit: privileged`, and `warn: privileged` _before_ chart installation (sync-wave pre-manifest).
- **No systemd `hostPath` Mounts**: Ensure node agents and DRA helper DaemonSets do not attempt to mount `/run/systemd` or `/etc/os-release` hostPaths expecting systemd D-Bus.
- **Talos System Extensions**: Pair the Talos `1.15` image schematic with NVIDIA open-kernel-module + `nvidia-container-toolkit` extensions so CDI specs are exposed cleanly to `containerd` and the DRA kubelet plugin.

### 3.2 Sharing & Preempting GPUs: Interactive ComfyUI vs. Batch Jobs

- **Device Taints & Tolerations (GA/Beta across `1.36`–`1.38`)**: Taint primary interactive GPUs (e.g., `homelab.dev/gpu-tier=interactive:NoSchedule` or DRA device taints) so background indexing/fine-tuning jobs only land on them when explicitly tolerated ([EKS 1.37 Guide](https://www.thecloudchef.io/2026/10/eks-137-upgrade-guide-hpa-scale-to-zero.html)).
- **Partitionable Devices (Beta since `1.36`)**: On MIG-capable datacenter GPUs (or vendor-sliced drivers), `ResourceSlice` advertises mutually exclusive partition configs dynamically—letting one GPU serve two small inference slices or coalesce into one full-VRAM slice without manual node reboots.
- **DRA Preemption (`DRAPreemption`, Alpha in `v1.38`)**: Enables `kube-scheduler` to evict lower-`PriorityClass` batch pods holding a `ResourceClaim` when a high-priority interactive ComfyUI or LLM pod requests the same GPU. Because `DRAPreemption` is **Alpha** in `v1.38`, it requires explicitly enabling the feature gate on `kube-apiserver` and `kube-scheduler` in Talos `machineConfig` (`cluster.apiServer.extraArgs` / `cluster.scheduler.extraArgs`) and should be staged on non-production nodes first.

## 4. Manifest-Based Admission Control (`staticManifestsDir`, `KEP #5793`) on Talos

Traditional `ValidatingAdmissionPolicy` objects live in `etcd`, creating a chicken-and-egg gap during bootstrap, disaster recovery, or `etcd` maintenance. Kubernetes `1.37+` promotes **Manifest-Based Admission Control (`staticManifestsDir`, Beta)** so `kube-apiserver` loads baseline CEL `ValidatingAdmissionPolicy` and `ValidatingAdmissionPolicyBinding` YAML files directly from disk:

- **Talos Integration**: Deliver immutable baseline policies via Talos `machine.files` (or control-plane `extraVolumes` mounted read-only into `kube-apiserver` with `--static-manifests-dir=/etc/kubernetes/admission-policies`).
- **Recommended Homelab/Fleet Baseline Policies**:
  1. Block `hostNetwork: true` / `privileged: true` outside explicitly allowlisted system namespaces (`kube-system`, `privileged-nvidia-dra-driver-gpu`, `cilium`).
  2. Enforce `ResourceClaim` / `PriorityClass` ceilings so untrusted workloads cannot claim `interactive-gpu-high` priority and preempt operator sessions.
  3. Require signed/pinned image digests on `Fleet` production namespaces.

## 5. Trade-Offs & Failure Modes

1. **Cold-Start UX vs. Power Savings**: Scaling a 24 GB GPU pod to zero saves substantial homelab electricity, but the first user after an idle window pays container start + CUDA init + model weight load latency (15–60 s). Keep model weights on local NVMe `hostPath`/local-PV caches rather than pulling from object storage on every `0 → 1` wake.
2. **Alpha Gate Churn (`DRAPreemption`)**: Enabling Alpha feature gates on Talos control planes carries upgrade-skew risk across Kubernetes minor versions; keep `DRAPreemption` isolated to homelab/staging until Beta graduation.
3. **Consumer GPU Partitioning Limits**: Consumer GeForce/RTX cards lack hardware NVIDIA MIG; DRA `Partitionable Devices` applies to MIG-capable GPUs or time-slicing/MPS drivers that explicitly expose partitionable `ResourceSlice` capacities.
4. **Metrics Pipeline Single Point of Failure**: If `prometheus-adapter` or the NATS exporter stalls, HPA `0 → 1` scaling silently hangs. Alert on stale external metrics and maintain a manual `kubectl scale` fallback.

## 6. Cross-Platform, Wasm & Android Implications

- Pure server/cluster control-plane infrastructure (Linux `x86_64` and `aarch64` Talos nodes).
- Indirectly benefits **`id` Android** and **browser/Wasm `Launchpad`** clients by cutting idle homelab/cloud GPU burn while exposing fast-waking ComfyUI / LLM endpoints over Cilium Gateway API.

## 7. Evidence Discipline (Verified Facts vs. Vendor Claims vs. Speculation)

- **Verified Facts**:
  - Kubernetes `v1.37` promoted HPA scale-to-zero (`KEP #2021`, `minReplicas: 0` with `Object`/`External` metrics only) and manifest-based admission (`staticManifestsDir`, `KEP #5793`) to Beta; `v1.38` (Dec 16, 2026) introduced Alpha `DRAPreemption` ([Kubernetes 1.36–1.38 Refresh](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md), [EKS 1.37 Guide](https://www.thecloudchef.io/2026/10/eks-137-upgrade-guide-hpa-scale-to-zero.html)).
  - NVIDIA's official Talos integration runs `nvidia-dra-driver-gpu` in a PSA-`privileged` namespace and explicitly skips `/run/systemd` and `/etc/os-release` hostPath mounts because Talos lacks systemd D-Bus ([NVIDIA AICR — Talos Integration](https://docs.nvidia.com/aicr/integrator-guide/talos-integration)).
- **Vendor Claims**:
  - Third-party blog estimates of HPA response lag ("2–4 minutes" in [ScaleOps](https://scaleops.com/blog/kubernetes-hpa/)) reflect worst-case CPU scraping + pod pull + readiness delays; external queue metrics with pre-cached NVMe model weights wake materially faster.
- **Speculation / Open Questions**:
  - Exact timeline for `DRAPreemption` Beta graduation (likely Kubernetes `1.39` or `1.40`) and consumer-GPU MPS/time-slicing parity in `nvidia-dra-driver-gpu`.

## 8. Concrete Relevance to `id`, Roc, Launchpad, Super & Fleet

- **`Fleet` & Homelab Threadripper / Talos `1.15` Cluster**: Adopt native `v1.38` HPA `minReplicas: 0` backed by NATS JetStream queue depth for ComfyUI and batch LLM jobs (retiring ad-hoc cron/idle scripts), deploy `nvidia-dra-driver-gpu` in a pre-labeled `privileged-nvidia-dra-driver-gpu` namespace, and ship baseline CEL admission policies via `staticManifestsDir` in Talos `machine.files`.
- **`Launchpad`, `Super` & `id`**: Route on-demand AI generation/summarization requests through NATS JetStream + Cilium Gateway API so `id` and `Super` clients gracefully display a "waking GPU worker" progress state during `0 → 1` cold starts rather than timing out.
- **`Roc`**: Pure Roc workers/CLIs that enqueue NATS JetStream inference jobs need zero Kubernetes awareness—they simply publish jobs and let `v1.38` HPA + DRA handle elastic GPU lifecycle.

## 9. Primary Citations

- [Kubernetes 1.36 to 1.38 (2026 Refresh) — Parent Deep-Dive](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)
- [Kubernetes v1.38 Release Announcement (Dec 16, 2026)](https://kubernetes.io/blog/2026/12/16/kubernetes-v1-38-release/)
- [Kubernetes v1.36 DRA Updates](https://kubernetes.io/blog/2026/05/07/kubernetes-v1-36-dra-136-updates/)
- [NVIDIA AI Cluster Runtime (AICR) — Talos Integration (`nvidia-dra-driver-gpu`)](https://docs.nvidia.com/aicr/integrator-guide/talos-integration)
- [The Cloud Chef — EKS 1.37 Upgrade Guide: HPA Scale-to-Zero & DRA Taints (Oct 31, 2026)](https://www.thecloudchef.io/2026/10/eks-137-upgrade-guide-hpa-scale-to-zero.html)
- [ScaleOps — Kubernetes HPA: Use Cases, Limitations & Best Practices](https://scaleops.com/blog/kubernetes-hpa/)
