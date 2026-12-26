# Kubernetes Taints and Tolerations: Effects, Matching Operators, and Eviction Semantics

- **Story / Refs**: `developing-today/code#21513`, `Refs #18437`, `Refs #20785`
- **Track / Cells**: Track F (`F400`-`F402`)
- **Primary Source**:
  - Kubernetes Documentation, _Taints and Tolerations_: https://kubernetes.io/docs/concepts/scheduling-eviction/taint-and-toleration/

## 1. Repulsion Model vs. Affinity

Whereas `nodeAffinity` is a Pod property that attracts Pods to matching nodes, **taints** are applied to Nodes (`kubectl taint nodes <node> key=value:Effect`) to repel Pods, and **tolerations** are declared in `PodSpec.tolerations` to permit (never force) scheduling onto tainted nodes.

- A Pod must tolerate **every** un-ignored taint on a node to be placed there.
- Combining node taints with `nodeAffinity` (or `nodeSelector`) is required to dedicate a node pool exclusively to a specific workload class (taints keep other Pods out; affinity pulls the target Pods in).

## 2. Taint Effects & Eviction Behavior

| Effect             | New Pod Scheduling                                                               | Already-Running Pods                                                                                                                                                                                             |
| ------------------ | -------------------------------------------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `NoSchedule`       | Hard reject unless Pod has matching toleration                                   | Unaffected (not evicted)                                                                                                                                                                                         |
| `PreferNoSchedule` | Soft preference to avoid; scheduler may still place Pod if no better node exists | Unaffected                                                                                                                                                                                                       |
| `NoExecute`        | Hard reject unless Pod has matching toleration                                   | Evicted immediately if untolerated; if tolerated with `tolerationSeconds`, evicted after that grace duration unless taint is removed first; if tolerated without `tolerationSeconds`, remains bound indefinitely |

## 3. Toleration Matching Rules & Built-In Node Taints

A toleration matches a taint when `key` and `effect` match (empty `key` with `operator: Exists` matches all keys; empty `effect` matches all effects) and:

- **`operator: Equal`** (default): `value` equals the taint's value.
- **`operator: Exists`**: matches any value (no `value` should be specified).
- **Numeric comparison operators** (where enabled, e.g. `Gt`/`Lt`): non-numeric taint values fail numeric matching; for `PreferNoSchedule`, failing the comparison lowers node score rather than hard-rejecting.
- **Built-in node condition taints**: The node lifecycle controller automatically applies `NoExecute` taints such as `node.kubernetes.io/not-ready` and `node.kubernetes.io/unreachable`; Kubernetes automatically injects default tolerations with `tolerationSeconds: 300` (5 minutes) so Pods tolerate transient node hiccups before eviction.
- **Device taints and tolerations**: Dynamic Resource Allocation (DRA) supports targeting taints at specific faulty or maintenance-mode hardware devices rather than tainting an entire node.

## 4. Verification Checklist for Scheduling & Eviction Specs

- Audit `NoExecute` taint rollouts to ensure critical system DaemonSets carry explicit tolerations before tainting active nodes.
- Avoid wildcard tolerations (`operator: Exists` with empty `key` and `effect`) on regular workloads so spot/GPU isolation taints are not bypassed.
- Verify `tolerationSeconds` is set deliberately on stateful workloads that need bounded failover timing under `node.kubernetes.io/unreachable`.
  - Kubernetes Documentation, _Taints and Tolerations_: https://kubernetes.io/docs/concepts/scheduling-eviction/taint-and-toleration/
    | Effect | New Pod Scheduling | Already-Running Pods |
    | --- | --- | --- |
    | `NoSchedule` | Hard reject unless Pod has matching toleration | Unaffected (not evicted) |
    | `PreferNoSchedule` | Soft preference to avoid; scheduler may still place Pod if no better node exists | Unaffected |
    | `NoExecute` | Hard reject unless Pod has matching toleration | Evicted immediately if untolerated; if tolerated with `tolerationSeconds`, evicted after that grace duration unless taint is removed first; if tolerated without `tolerationSeconds`, remains bound indefinitely |
