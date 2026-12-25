# Starter Draft: Kubernetes 1.38 DRA Preemption & Scale-to-Zero GPU Workloads on Talos 1.15

- **Slug**: `kubernetes-138-dra-preemption-and-scale-to-zero-gpu-workloads-starter`
- **Lane**: `databases-authz-infra` (Lane 4)
- **Batch**: `lane4-b054`
- **Status**: `r1` (starter draft)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Tracking**: `Refs #20785`
- **Parent Deep-Dive**: [Kubernetes 1.36 to 1.38 (2026 Refresh): Workload-Aware Scheduling Core, DRA Evolution, Fine-Grained Kubelet AuthZ & Scale-to-Zero HPA](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)

## Open Questions to Verify in Next Pass

1. **HPA Scale-to-Zero (`KEP #2021`) for Homelab ComfyUI / LLM Inference**: Design an external-metric adapter (e.g., NATS JetStream pending count or Envoy/Cilium Gateway queue metric) to drive `spec.minReplicas: 0` cleanly on Kubernetes `1.38`.
2. **DRA Partitionable Devices + Taints**: Validate NVIDIA/AMD DRA driver compatibility on Talos `1.15` for sharing or tainting homelab GPUs across interactive ComfyUI vs. batch jobs.
3. **Manifest-Based Admission (`staticManifestsDir`)**: Evaluate shipping baseline CEL security policies via Talos control-plane manifests so guardrails remain enforced during etcd maintenance.
