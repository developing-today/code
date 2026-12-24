# Kubernetes v1.36 DRA Partitionable GPUs & Device Taints on Talos Homelab (Starter Draft)

- **Slug**: `kubernetes-136-dra-partitionable-gpus-and-device-taints-on-talos-starter`
- **Category**: Kubernetes DRA & Homelab GPU Operations
- **Lane**: `databases-authz-infra` (Lane 4)
- **Status**: `r1` (starter)
- **Last Researched**: `2026-12-24`
- **Next Refresh**: `2027-03-24`
- **Related Items**:
  - [Kubernetes v1.36 Dynamic Resource Allocation (DRA)](./kubernetes-136-dra-prioritized-lists-partitionable-gpus-and-device-taints-2026.md)
  - [Kubernetes 1.36–1.38 DRA, cgo-Free Kubelet & Gateway API (2026)](./kubernetes-136-to-138-dra-cgo-free-kubelet-and-gateway-api-2026.md)
- **Tracking**: `Refs #20785`

## Working Hypothesis

Enabling DRA Beta features (Extended Resource Support, Device Taints, and Resource Health Status) on Talos/Kubernetes v1.36+ lets `fleet` and homelab GPU clusters isolate individual faulty/reserved GPUs and fall back across heterogeneous accelerators via Stable Prioritized Lists without rewriting every legacy Pod spec.

## Open Questions & Prototype Plan

1. Validate NVIDIA/AMD DRA driver compatibility with Talos Linux `1.14+` kernel extensions and `ResourceHealthStatus`.
2. Test Device Taints + Tolerations for isolating ComfyUI/inference workloads from general CI GPU jobs on a single node.
