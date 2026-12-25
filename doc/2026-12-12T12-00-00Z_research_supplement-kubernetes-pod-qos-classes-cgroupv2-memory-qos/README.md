# Track F Supplement (F76-F78): Kubernetes Pod QoS Classes (Guaranteed/Burstable/BestEffort) & cgroup v2 Memory QoS

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Linux, Containers, Kubernetes & Runtime Infrastructure) -- `F76`, `F77`, `F78`
- **Created**: 2026-12-12T12:00:00Z

## 1. Scope & Motivation

When a Kubernetes node experiences memory pressure, the kubelet evicts Pods
and the Linux kernel OOM-killer selects victims using Quality of Service (QoS)
classifications assigned at Pod creation time. Misconfiguring even a single
sidecar or init container silently downgrades a Pod from `Guaranteed` to
`Burstable`, exposing critical stateful services to premature eviction and
removing cgroup v2 `memory.min` protection.

## 2. QoS Classification & cgroup v2 Tiered Protection (`F76`)

| QoS Class        | Assignment Criteria                                                                                              | Eviction Order & cgroup v2 `TieredReservation`                                                                                                                                            |
| ---------------- | ---------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`Guaranteed`** | Every app AND init container has non-zero CPU + memory `requests == limits` (or Pod-level equal requests/limits) | Evicted **last**; with `TieredReservation`, sets `memory.min = requests` (kernel will not reclaim under pressure); eligible for static exclusive CPUs                                     |
| **`Burstable`**  | Does not meet `Guaranteed`, and at least one container (or Pod) specifies a CPU or memory request or limit       | Evicted after `BestEffort`; with `TieredReservation`, sets `memory.low = requests` (preferential retention, reclaimable under extreme pressure) and `memory.high` throttling when enabled |
| **`BestEffort`** | No container specifies any CPU or memory request or limit                                                        | Evicted **first** under node pressure; receives no cgroup v2 memory protection (`memory.min`/`memory.low`)                                                                                |

Key lifecycle rule:

- **Immutable QoS Class**: Kubernetes assigns QoS at Pod creation and never
  changes it; in-place Pod resize requests that would alter a Pod's QoS class
  are rejected by admission.
- **Scheduler Preemption Independence**: `kube-scheduler` preemption uses
  `PriorityClass`, NOT QoS class; QoS governs node-pressure eviction and
  cgroup memory protection.

Primary references:

- Kubernetes Official Docs -- Pod Quality of Service Classes (`Guaranteed`, `Burstable`, `BestEffort`, cgroup v2 Memory QoS): https://kubernetes.io/docs/concepts/workloads/pods/pod-qos/
- Kubernetes Official Docs -- Configure Quality of Service for Pods: https://kubernetes.io/docs/tasks/configure-pod-container/quality-service-pod/

## 3. Common Configuration Pitfalls (`F77`)

- **Forgotten Init Container or Injected Sidecar Breaking `Guaranteed`**:
  Service-mesh proxies or log-shipping sidecars that omit equal CPU/memory
  `requests == limits` silently demote the entire Pod from `Guaranteed` to
  `Burstable`.
- **Confusing QoS With `PriorityClass`**: Setting `Guaranteed` QoS does NOT
  prevent `kube-scheduler` from preempting the Pod for a higher-priority Pod
  during scheduling; critical workloads need both `PriorityClass` and QoS.
- **Unplanned In-Place Resize Rejection**: Attempting to raise `limits` above
  `requests` on a `Guaranteed` Pod via `/resize` fails admission because it
  would change QoS to `Burstable`.

## 4. Workload Resource Guidelines for ID (`F78`)

1. **Assign `Guaranteed` QoS (`requests == limits`) to Stateful & Control-Plane
   Pods**: Audit every init container and sidecar in the Pod template so none
   downgrade the class.
2. **Pair `Guaranteed` QoS With Explicit `PriorityClass` for Tier-0 Services**:
   Protect critical workloads against both kubelet node-pressure eviction and
   scheduler preemption.
3. **Avoid `BestEffort` in Production Namespaces**: Enforce default requests
   via `LimitRange` so production Pods never land in the first-to-be-evicted
   tier unintentionally.
   | QoS Class | Assignment Criteria | Eviction Order & cgroup v2 `TieredReservation` |
   | --- | --- | --- |
   | **`Guaranteed`** | Every app AND init container has non-zero CPU + memory `requests == limits` (or Pod-level equal requests/limits) | Evicted **last**; with `TieredReservation`, sets `memory.min = requests` (kernel will not reclaim under pressure); eligible for static exclusive CPUs |
   | **`Burstable`** | Does not meet `Guaranteed`, and at least one container (or Pod) specifies a CPU or memory request or limit | Evicted after `BestEffort`; with `TieredReservation`, sets `memory.low = requests` (preferential retention, reclaimable under extreme pressure) and `memory.high` throttling when enabled |
   | **`BestEffort`** | No container specifies any CPU or memory request or limit | Evicted **first** under node pressure; receives no cgroup v2 memory protection (`memory.min`/`memory.low`) |
