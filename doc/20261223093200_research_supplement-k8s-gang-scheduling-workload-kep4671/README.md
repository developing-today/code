# Kubernetes KEP-4671: Gang Scheduling using the Workload API

- Story: `developing-today/code#21513` (Track F, cells `F781-F783`; parent `#18437`, epic `#20785`)
- Primary Source: Kubernetes Enhancements `KEP-4671` (SIG Scheduling), "Gang Scheduling" (`https://github.com/kubernetes/enhancements/issues/4671`)
- Supporting Context: Kubernetes Scheduling Framework (`https://kubernetes.io/docs/concepts/scheduling-eviction/scheduling-framework/`)

## 1. Problem Statement

The default `kube-scheduler` schedules Pods one at a time. For tightly coupled distributed workloads (e.g., distributed ML training jobs, MPI/Ray/Spark executors, or consensus-quorum bring-up), scheduling `N - 1` of `N` Pods when the cluster lacks capacity for the `N`-th Pod causes:

- **Resource Deadlock**: Two competing jobs each acquire half the cluster's GPUs, preventing either from reaching its minimum quorum while both block indefinitely.
- **Wasted Compute & Billing**: Running workers spin waiting for peer ranks that remain `Pending`.
- **Fragmented External Workarounds**: Historically, operators had to install third-party CRDs and out-of-tree plugins (`scheduler-plugins` `Coscheduling`, Volcano, Kueue) with divergent `PodGroup` schemas.

KEP-4671 brings first-class, in-tree **gang (all-or-nothing) scheduling** to `kube-scheduler` built on top of the core `scheduling.k8s.io` Workload / PodGroup abstraction.

## 2. Core Data Model and Quorum Semantics

A gang-scheduled workload declares a `PodGroup` (within or referenced by a `Workload` object) carrying a **gang policy**:

- **`minCount`**: Minimum number of Pods in the `PodGroup` that must be concurrently schedulable before any Pod in the group is allowed to bind to a node.
- **Pod Membership Reference**: Each member Pod references its `Workload` / `PodGroup` via `spec.schedulingGroup` (or workload reference field), allowing `kube-scheduler` to correlate sibling Pods without ad-hoc label selectors.
- **All-or-Nothing Binding**: Pods are evaluated through `PreFilter`/`Filter`/`Score`/`Reserve` and then held at the **Permit** extension point in a `Wait` state until at least `minCount` Pods from the same `PodGroup` have reserved placements.

## 3. Scheduling Framework Lifecycle

| Extension Point            | Gang Scheduling Behavior                                                                                                                                                       |
| -------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `PreEnqueue` / `QueueSort` | Holds or orders sibling Pods so incomplete groups (fewer than `minCount` Pods created) do not churn the scheduling queue prematurely                                           |
| `Reserve`                  | Temporarily reserves node resources (CPU, memory, GPUs, DRA claims) in the scheduler cache for each candidate Pod                                                              |
| `Permit`                   | Returns `Wait` with a bounded timeout until `reserved_count >= minCount`; once quorum is reached, calls `Allow()` on all waiting sibling Pods atomically                       |
| `Unreserve`                | If the `Permit` timeout expires or a sibling fails to find a feasible node, releases all reserved resources for the group so competing workloads can progress without deadlock |

## 4. Operational Guardrails

1. **Bounded Wait Timeouts**: Keeping the `Permit` wait timeout tight prevents half-reserved gangs from starving smaller interactive workloads during cluster saturation.
2. **Preemption Interaction**: Gang preemption must evaluate whether preempting victims frees enough aggregate capacity for the _entire_ `minCount` group rather than evicting Pods for a single member that will subsequently time out in `Permit`.
3. **Autoscaler Alignment**: Cluster Autoscaler / Karpenter must recognize `PodGroup` quorum demands as an atomic scale-up unit so node provisioning does not stop short of `minCount`.

## 5. Relevance to `developing-today/code`

For `fleet` / `atlas` multi-node worker scheduling and batch pipelines, KEP-4671 establishes the canonical Kubernetes-native contract for co-scheduling without maintaining custom out-of-tree scheduler forks.
