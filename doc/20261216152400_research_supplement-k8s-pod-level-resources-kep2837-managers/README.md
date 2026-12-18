# Kubernetes Pod-Level Resource Specifications and Resource Managers (KEP-2837)

- **Batch**: `21513-b256` (`Track F`, cells `F337`-`F339`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Motivation and Lifecycle

Historically, Kubernetes required operators to budget CPU and memory separately on every container in a multi-container Pod, making it awkward to share headroom among primary workloads and auxiliary sidecars without over-provisioning. **KEP-2837** (led by SIG Scheduling and SIG Autoscaling) introduces Pod-level `spec.resources` (`requests` and `limits`) so a Pod declares an aggregate resource budget shared across its constituent containers:

- **v1.32**: `PodLevelResources` introduced as Alpha.
- **v1.34**: `PodLevelResources` graduated to Beta, with HorizontalPodAutoscaler (HPA) support and integration with in-place Pod resize improvements.
- **v1.36**: **Pod-Level Resource Managers** (`PodLevelResourceManagers` + `PodLevelResources` feature gates) introduced as Alpha, extending kubelet's **Topology Manager**, **CPU Manager**, and **Memory Manager** from a strictly per-container allocation model to a hybrid pod-centric model.

## 2. Pod-Level Resource Managers and Topology Scopes (v1.36 Alpha)

| Topology Manager Scope | Allocation Model                                                                                                                                                                                                                                                                   | Typical Workload Pattern                                                                                                                                                                                                                                                |
| ---------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`pod` scope**        | Kubelet performs a single NUMA alignment for the entire Pod's `spec.resources` budget. Guaranteed containers claim exclusive CPU/memory slices from that NUMA node; remaining Pod budget forms a **pod shared pool** isolated from both exclusive slices and the rest of the node. | Tightly-coupled database Pod (`8` CPU / `16Gi` Pod budget) with a `6` CPU / `12Gi` Guaranteed database container plus metrics-exporter and backup-agent sidecars (`restartPolicy: Always`) sharing the remaining `2` CPU / `4Gi` pod shared pool on the same NUMA node. |
| **`container` scope**  | Kubelet evaluates NUMA alignment per container while enforcing the overall Pod `spec.resources` cap.                                                                                                                                                                               | GPU-accelerated ML training container receiving exclusive NUMA-aligned CPUs/memory (`3` CPU / `6Gi` inside a `4` CPU / `8Gi` Pod budget) alongside a service-mesh sidecar running in the general node-wide shared pool.                                                 |

### Example Manifest Sketch (`pod` Scope Hybrid Budget)

```yaml
apiVersion: v1
kind: Pod
metadata:
  name: tightly-coupled-database
spec:
  resources:
    requests:
      cpu: "8"
      memory: "16Gi"
    limits:
      cpu: "8"
      memory: "16Gi"
  initContainers:
    - name: metrics-exporter
      image: metrics-exporter:v1
      restartPolicy: Always
    - name: backup-agent
      image: backup-agent:v1
      restartPolicy: Always
  containers:
    - name: database
      image: database:v1
      resources:
        requests:
          cpu: "6"
          memory: "12Gi"
        limits:
          cpu: "6"
          memory: "12Gi"
```

## 3. Operational Considerations

1. **Feature Gate Pairing**: Using Pod-Level Resource Managers on Kubernetes v1.36+ requires enabling both `PodLevelResources` and `PodLevelResourceManagers` on the kubelet.
2. **Quota and LimitRange Awareness**: In namespaces governed by `ResourceQuota` and `LimitRange`, verify that aggregate Pod-level requests/limits align with namespace enforcement and container defaults so Pods remain schedulable.
3. **Sidecar Efficiency**: Co-locating auxiliary sidecars in a pod shared pool avoids burning dedicated exclusive CPU cores on low-utilization agents while preserving strict NUMA locality and CFS isolation for the primary container.

## 4. Primary References

- Kubernetes Blog -- _Kubernetes v1.36: Pod-Level Resource Managers (Alpha)_ (May 2026): https://kubernetes.io/blog/2026/05/01/kubernetes-v1-36-feature-pod-level-resource-managers-alpha/
- Kubernetes Blog -- _Kubernetes v1.34: Of Wind & Will_ (August 2025): https://kubernetes.io/blog/2025/08/27/kubernetes-v1-34-release/
