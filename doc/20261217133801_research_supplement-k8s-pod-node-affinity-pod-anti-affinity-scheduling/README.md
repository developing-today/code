# Kubernetes Pod Scheduling: `nodeAffinity`, `podAffinity`, `podAntiAffinity`, and `nodeSelector` vs. `nodeName`

- **Track / Cells**: Track F (`F397`-`F399`)
- **Batch / Seat**: `21513-b301` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - [Kubernetes: Assigning Pods to Nodes](https://kubernetes.io/docs/concepts/scheduling-eviction/assign-pod-node/)
  - [Kubernetes: Assign Pods to Nodes using Node Affinity](https://kubernetes.io/docs/tasks/configure-pod-container/assign-pods-nodes-using-node-affinity/)

## 1. Placement Mechanisms Comparison

Kubernetes offers four primary mechanisms to steer Pod placement across cluster nodes:

| Mechanism                         | Evaluation Stage                       | Semantics & Trade-Offs                                                                                                                                 |
| --------------------------------- | -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `nodeSelector`                    | Scheduler Filter                       | Simplest exact key=value AND match against node labels; recommended when hard label equality suffices.                                                 |
| `nodeAffinity`                    | Scheduler Filter (hard) / Score (soft) | Expressive matchExpressions (`In`, `NotIn`, `Exists`, `DoesNotExist`, `Gt`, `Lt`) with weighted soft preferences.                                      |
| `podAffinity` / `podAntiAffinity` | Scheduler Filter (hard) / Score (soft) | Constrains placement relative to labels on _other_ Pods within a `topologyKey` domain (e.g., `kubernetes.io/hostname`, `topology.kubernetes.io/zone`). |
| `nodeName`                        | Bypasses Scheduler                     | Kubelet on the named node directly attempts placement, overruling `nodeSelector` and affinity rules; risks unscheduled or resource-starved failures.   |

## 2. Hard Filtering vs. Soft Weighted Scoring

Both node affinity and inter-pod affinity/anti-affinity split into two enforcement tiers:

- **`requiredDuringSchedulingIgnoredDuringExecution` (Hard)**: Evaluated during the scheduler's Filter phase. A Pod cannot bind to a node unless every required rule is satisfied. Existing running Pods are **not** evicted if node or Pod labels later change (`IgnoredDuringExecution`).
- **`preferredDuringSchedulingIgnoredDuringExecution` (Soft)**: Evaluated during the scheduler's Score phase. Each matching rule contributes its integer `weight` (1--100) to the node's total priority score alongside other scheduler plugins; highest-scoring nodes are preferred.

### Asymmetric Evaluation of Existing Pods' Soft Rules

When scheduling a new Pod, `kube-scheduler` evaluates:

1. The new Pod's hard and soft `podAffinity`/`podAntiAffinity` rules against existing Pods.
2. Existing Pods' **hard** `podAntiAffinity` / `podAffinity` rules where applicable.
3. Existing Pods' **soft** (`preferredDuringSchedulingIgnoredDuringExecution`) affinity and anti-affinity rules are **ignored** when placing the new Pod.

## 3. Anti-Deadlock Symmetric Self-Affinity and Label Security

- **First-Pod Co-Location Exception**: If a workload specifies required `podAffinity` targeting its own labels, the first replica does not deadlock: when no other Pod matches the namespace and selector, the Pod matches its own terms, and the candidate node carries all requested topology keys, the scheduler permits initial placement.
- **Node Restriction Label Prefix**: For compliance-sensitive placement (such as FIPS or PCI-DSS nodes), label nodes using the `node-restriction.kubernetes.io/` prefix so compromised kubelets cannot self-label into restricted pools.
- **Scalability Note**: Inter-pod affinity/anti-affinity requires inspecting Pod labels across topology domains on every scheduling cycle; prefer `topologySpreadConstraints` or `nodeAffinity` for large clusters when strict pairwise Pod co-location/separation is unnecessary.
  | Mechanism | Evaluation Stage | Semantics & Trade-Offs |
  | --- | --- | --- |
  | `nodeSelector` | Scheduler Filter | Simplest exact key=value AND match against node labels; recommended when hard label equality suffices. |
  | `nodeAffinity` | Scheduler Filter (hard) / Score (soft) | Expressive matchExpressions (`In`, `NotIn`, `Exists`, `DoesNotExist`, `Gt`, `Lt`) with weighted soft preferences. |
  | `podAffinity` / `podAntiAffinity` | Scheduler Filter (hard) / Score (soft) | Constrains placement relative to labels on _other_ Pods within a `topologyKey` domain (e.g., `kubernetes.io/hostname`, `topology.kubernetes.io/zone`). |
  | `nodeName` | Bypasses Scheduler | Kubelet on the named node directly attempts placement, overruling `nodeSelector` and affinity rules; risks unscheduled or resource-starved failures. |
