# Kubernetes Kueue v0.21 + Karpenter v1.14 `CapacityBuffers` & Linux PSI Resource Contention Telemetry (2026)

- **Slug**: `kueue-karpenter-capacitybuffers-and-psi-contention-2026`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b055`
- **Status**: `r2` (deep-dive)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-06-24`
- **Tracking**: `Refs #20785`
- **Related Articles**:
  - [Kubernetes 1.35 (Timbernetes, 2025-2026): In-Place Pod Resize, Gang Scheduling & Ingress-NGINX Phaseout](./kubernetes-135-timbernetes-2025-2026-stable-in-place-pod-resize-memory-decrease-gang-scheduling-kyaml-and-ingress-nginx-cgroup-v1-phaseout-2026.md)
  - [Talos Linux v1.14–v1.15.0 (Talos Hypervisor & CRI TPM Lock) & Sidero Omni 1.15](./talos-linux-115-hypervisor-tpm-lock-and-sidero-omni-115-2026.md)
  - [Starter: Kubelet PSI Contention Dashboards & Kueue CapacityBuffers for Homelab & Fleet GPU Clusters](./psi-contention-dashboards-and-kueue-capacitybuffers-starter.md)

## Executive Summary

Two December 2026 Kubernetes engineering updates directly improve how clusters schedule bursty AI/batch workloads and diagnose tail-latency spikes on shared nodes:

1. **Kueue `v0.21` + Karpenter `v1.14` `CapacityBuffers` (`KEP-5133`, Dec 8, 2026)**: Closes the long-standing admission gap where Kueue could admit GPU jobs before Karpenter had actually provisioned nodes (since Karpenter does not implement `ProvisioningRequest`). With the alpha `CapacityBuffer` admission check (`CapacityBufferACC` in Kueue, `CapacityBuffer` in Karpenter), Kueue holds quota until Karpenter confirms capacity or releases quota on `timeoutSeconds` ([Kueue + Karpenter CapacityBuffers](https://kubernetes.io/blog/2026/12/08/kueue-karpenter-capacitybuffers/)).
2. **Linux Pressure Stall Information (PSI) Metrics GA (`v1.36+`, May 12 & Dec 1, 2026)**: Now stable and enabled by default in kubelet (`/metrics/cadvisor` & Summary API) on Linux `>= 4.20` with `cgroup v2` and `CONFIG_PSI=y`, PSI measures _waiting time_ (`avg10`, `avg60`, `avg300`) at negligible overhead (`<= 0.1` cores / ~2.5% in SIG Node 80+ pod tests), exposing hidden scheduling contention that `kubectl top` CPU utilization completely misses ([K8s 1.36 PSI GA](https://kubernetes.io/blog/2026/05/12/kubernetes-v1-36-psi-metrics-ga/), [Beyond CPU Utilization: Using PSI](https://kubernetes.io/blog/2026/12/01/using-psi-to-diagnose-kubernetes-resource-contention/)).

## Technical Deep-Dive (Verified)

### 1. Diagnosing Tail Latency with PSI vs. `kubectl top`

In the Kubernetes SIG Node / December 1, 2026 benchmark (2 CPUs on a worker node, `cgroup v2` + PSI):

| Scenario  | Workload Shape                       | What `kubectl top` Shows                    | What Pod-Level CPU PSI (`some`) Shows | Operational Diagnosis                                                     |
| --------- | ------------------------------------ | ------------------------------------------- | ------------------------------------- | ------------------------------------------------------------------------- |
| **Run A** | 1 pod, 2 busy loops on 2 CPUs        | High utilization                            | **Low pressure**                      | Work fits cleanly; utilization alone is not a problem                     |
| **Run B** | 3 pods, 6 busy loops on 2 CPUs       | ~616m–708m per pod (looks deceptively calm) | **69%, 99.73%, 99.79% CPU pressure**  | Severe runnable-queue contention; fix placement/requests                  |
| **Run C** | Pod with 500m CPU limit on idle node | Node has spare CPU                          | **High pressure on that pod**         | Self-inflicted CFS throttling; check throttling counters, don't add nodes |

### 2. Kueue `v0.21` + Karpenter `v1.14` `CapacityBuffers` Workflow & Alpha Caveats

- **Workflow**: Kueue reserves `ClusterQueue` quota -> creates a `CapacityBuffer` (`CapacityBufferConfig` specifying e.g. `managedResources: [nvidia.com/gpu]` and `timeoutSeconds: 600`) -> Karpenter provisions nodes -> Kueue admits the workload only once capacity is reported, or releases quota and requeues on timeout ([Kueue CapacityBuffers](https://kubernetes.io/blog/2026/12/08/kueue-karpenter-capacitybuffers/)).
- **Verified Alpha Limitations**:
  1. Buffers are deleted once Pods are created (not yet "capped" for the lifetime of the workload).
  2. Status conditions are not yet standardized across autoscalers (Karpenter can report room while new nodes are still booting).
  3. No fast-fail signal yet for permanently unprovisionable capacity — Kueue waits until `timeoutSeconds` expires.

## Relevance to `developing-today/code` (Threadripper Homelab, Talos `1.15`, Fleet)

- **Immediate Win on Talos `v1.15.0` (Linux `7.3.10`, K8s `1.38`, `cgroup v2`)**: Kubelet PSI metrics are already GA and zero-config — scraping `/metrics/cadvisor` PSI (`some`/`full` CPU, memory, and I/O stall counters) lets us catch noisy-neighbor contention on co-located Threadripper services (databases, Nix builders, ComfyUI) that CPU % hides.
- **Cloud Bursting with Kueue + Karpenter**: Keep `CapacityBuffers` (`KEP-5133`) on watch for Fleet cloud GPU clusters once capped buffers and standardized node-ready status graduate to Beta.

## Primary Citations

1. [Kueue Now Works with Karpenter: Capacity-Aware Admission with CapacityBuffers (Kubernetes Blog, Dec 8, 2026)](https://kubernetes.io/blog/2026/12/08/kueue-karpenter-capacitybuffers/) — `KEP-5133`, Kueue `v0.21` + Karpenter `v1.14`, `CapacityBufferConfig`, alpha limitations.
2. [Beyond CPU Utilization: Using PSI to Diagnose Kubernetes Resource Contention (Kubernetes Blog, Dec 1, 2026)](https://kubernetes.io/blog/2026/12/01/using-psi-to-diagnose-kubernetes-resource-contention/) — 3-run PSI diagnostic matrix (69%–99.79% pressure vs. `kubectl top`).
3. [Kubernetes v1.36: PSI Metrics for Kubernetes Graduates to GA (Kubernetes Blog, May 12, 2026)](https://kubernetes.io/blog/2026/05/12/kubernetes-v1-36-psi-metrics-ga/) — GA status in `v1.36`, `CONFIG_PSI=y` + `cgroup v2`, 80+ pod kubelet overhead validation (`<= 0.1` cores / 2.5%).
