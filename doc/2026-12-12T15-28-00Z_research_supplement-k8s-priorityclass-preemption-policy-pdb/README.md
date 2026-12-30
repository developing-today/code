# Track F Supplement (F85-F87): Kubernetes PriorityClass, Non-Preempting Queues & PDB Semantics

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Cloud Infrastructure, Containers & Orchestration) -- `F85`, `F86`, `F87`
- **Created**: 2026-12-12T15:28:00Z

## 1. Scope & Motivation

When a Kubernetes cluster approaches CPU or memory saturation, the default
scheduler must decide which pending Pods enter nodes first and whether running
lower-priority Pods should be evicted to make room. `PriorityClass` resources
assign integer priority values to Pods, governing both **scheduling queue
order** and **preemption**. Misconfigured priorities -- especially unrestricted
access to high-priority classes or misunderstanding how preemption interacts
with `PodDisruptionBudget` (PDB) -- can trigger cascading evictions across
stateful or latency-sensitive workloads.

## 2. `PriorityClass` Fields & `preemptionPolicy: Never` (`F85`)

| Field / Policy                                         | Behavior                                                                                                         | Typical Use Case                                                                                      |
| ------------------------------------------------------ | ---------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------- |
| **`value`**                                            | 32-bit integer (`<= 1,000,000,000` for user-defined classes; higher values reserved for system-critical classes) | Separate control-plane/critical services, standard production workloads, and batch/best-effort jobs   |
| **`preemptionPolicy: PreemptLowerPriority`** (default) | Scheduler may evict lower-priority Pods on a node so this Pod can schedule                                       | Latency-sensitive APIs, ingress controllers, cluster telemetry/security agents                        |
| **`preemptionPolicy: Never`**                          | Pod jumps ahead of lower-priority pending Pods in the scheduling queue, but **never** evicts running Pods        | Batch/ML/data-science jobs that should claim freed capacity first without discarding in-progress work |
| **`globalDefault: true`**                              | Applied automatically to Pods that omit `priorityClassName` (at most one per cluster)                            | Baseline tier for unannotated workloads                                                               |

## 3. Preemption Interaction with `PodDisruptionBudget` (`F86`)

- **PDB Enforcement During Preemption Is Best-Effort**: Unlike voluntary
  evictions via the Eviction API (e.g., `kubectl drain`), scheduler preemption
  treats `PodDisruptionBudget` as **best-effort**, not a hard guarantee.
- **Victim Selection Rule**: The scheduler first tries to select lower-priority
  victims whose eviction does not violate any PDB. However, if **no** such
  victims exist and the higher-priority Pod still cannot schedule, preemption
  proceeds anyway and evicts lower-priority Pods **even if their PDBs are
  violated**.
- **Anti-Starvation & Affinity Caveat**: If a lower-priority Pod has inter-Pod
  affinity requirements that a higher-priority Pod depends on, preemption logic
  avoids breaking those constraints, which can delay scheduling if tiers are
  tangled.

## 4. Operational Guardrails (`F87`)

- **Gate High-Priority Classes with `ResourceQuota`**: Restrict namespaces from
  consuming high-priority `PriorityClass` names via `ResourceQuota` `scopeSelector`
  (`PriorityClass` scope) so untrusted tenants cannot starve critical services.
- **Use `preemptionPolicy: Never` for Batch Queues**: Give high-importance
  batch jobs a higher integer `value` with `preemptionPolicy: Never` so they
  take the next naturally freed node without killing long-running checkpoints.
- **Never Rely on PDB Alone Against Higher-Priority Tiers**: Protect stateful
  services by placing them in an equal-or-higher `PriorityClass` tier rather
  than assuming a PDB will block preemption from a higher tier.

## 5. Primary References

- Kubernetes Official Documentation -- Pod Priority and Preemption (`preemptionPolicy`, PDB best-effort semantics):
  https://kubernetes.io/docs/concepts/scheduling-eviction/pod-priority-preemption/
