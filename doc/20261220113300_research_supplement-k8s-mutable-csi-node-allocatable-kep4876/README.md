# Research Supplement: Kubernetes KEP-4876 -- Mutable CSI Node Allocatable Count

- **Batch / Track / Cells**: `21513-b440` / Track F / `F583-F585`
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Kubernetes Documentation, "Node-specific Volume Limits" (`https://kubernetes.io/docs/concepts/storage/storage-limits/`)
  - Kubernetes Blog, "Kubernetes v1.34: Mutable CSI Node Allocatable Graduates to Beta", September 11, 2025 (`https://kubernetes.io/blog/2025/09/11/kubernetes-v1-34-mutable-csi-node-allocatable-count/`)

## 1. Problem: Stale Static Volume Attachment Limits

Traditionally, CSI drivers reported a static maximum volume attachment count (`CSINode.spec.drivers[*].allocatable.count`) only once at driver initialization. In cloud and multi-device environments, actual attachable slot capacity changes dynamically when:

- Volumes are attached or detached outside Kubernetes control.
- Network interfaces (ENIs) or specialized PCIe devices (GPUs, NICs) consume shared instance attachment slots.
- Multiple CSI drivers share an underlying per-node attachment budget.

Stale static limits caused `kube-scheduler` to place stateful pods onto saturated nodes, leaving them wedged in `ContainerCreating`.

## 2. Periodic and Reactive Update Mechanisms (KEP-4876)

Introduced as Alpha in v1.33, Beta in v1.34 (enabled by default in v1.35), and **Stable (GA) in Kubernetes v1.36** (`MutableCSINodeAllocatableCount` feature gate on `kube-apiserver` and `kubelet`), KEP-4876 makes `CSINode.spec.drivers[*].allocatable.count` mutable via two mechanisms:

1. **Periodic Refresh**: A `CSIDriver` object can configure `spec.nodeAllocatableUpdatePeriodSeconds` (minimum enforced interval: `10` seconds; e.g., `60`), instructing `kubelet` to periodically invoke the CSI driver's `NodeGetInfo` RPC and update `CSINode` allocatable capacity.
2. **Reactive Update on `ResourceExhausted`**: If a volume attachment fails with gRPC status code `8` (`ResourceExhausted`), `kubelet` immediately refreshes the driver's allocatable count and marks affected pods as `Failed` so workload controllers can recreate and reschedule them onto nodes with real capacity.

## 3. Verification & Handoff Notes

- Docs-only additive supplement; `compiled_by_producer: false`.
- Integrator verification: check ASCII cleanliness, confirm primary source URLs resolve, and run repository markdown/doc checks if configured.
