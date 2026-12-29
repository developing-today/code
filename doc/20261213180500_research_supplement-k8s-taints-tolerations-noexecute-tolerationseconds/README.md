# Research Supplement: Kubernetes Taints & Tolerations -- `NoExecute` & `tolerationSeconds`

- **Batch**: `21513-b121` (`code-producer-seat`)
- **Track / Cells**: Track F (`F157`-`F159`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes node taint repulsion, pod toleration matching operators, `NoExecute` eviction timing, and default node-condition tolerations from [Taints and Tolerations -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/scheduling-eviction/taint-and-toleration/) and the [Kubernetes `Toleration` v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/definitions/toleration-v1/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Taint Effects & Toleration Matching

- **Repulsion vs. Attraction**: Whereas Node Affinity attracts pods to nodes, **taints** on a node repel pods unless the pod declares matching **tolerations** in `PodSpec.tolerations`. Tolerations permit scheduling onto a tainted node but do not guarantee it (dedicated node pools therefore pair taints with node affinity).
- **Three Effects**:
  - `NoSchedule`: Hard scheduling filter; new pods without a matching toleration are never scheduled onto the node, while already-running pods remain undisturbed.
  - `PreferNoSchedule`: Soft scheduling preference; the scheduler tries to avoid placing non-tolerating pods on the node if alternatives exist.
  - `NoExecute`: Prevents scheduling of non-tolerating pods AND **evicts already-running pods** that lack a matching toleration.
- **Matching Operators**: `Equal` (default: key, effect, and value must match), `Exists` (wildcard on value; `value` must be empty; an empty `key` with `Exists` matches all keys/values), and numeric comparison operators `Gt` / `Lt` (comparing signed 64-bit integer values, gated behind `TaintTolerationComparisonOperators`).

### 2.2 `tolerationSeconds` & Built-In Node Condition Taints

- **`NoExecute` Eviction Timing**: For `NoExecute` taints, pods without a matching toleration are evicted immediately; pods with a matching toleration and no `tolerationSeconds` remain bound forever; pods with `tolerationSeconds` remain bound for that duration (0 or negative values evict immediately) and stay un-evicted if the taint clears before the timer expires. `tolerationSeconds` is ignored for `NoSchedule` and `PreferNoSchedule`.
- **Automatic Node-Condition Tolerations**: Kubernetes automatically injects 300-second (5-minute) `NoExecute` tolerations for `node.kubernetes.io/not-ready` and `node.kubernetes.io/unreachable` on ordinary pods, whereas `DaemonSet` pods receive unbounded `NoExecute` tolerations (no `tolerationSeconds`) so node-level daemons are never evicted on transient node disconnects.

## 3. Architecture & Operational Guardrails

| Hazard                                                             | Root Cause                                                                   | Guardrail                                                                                                                         |
| ------------------------------------------------------------------ | ---------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------- |
| Dedicated GPU/high-memory workload lands on general nodes          | Adding a `NoSchedule` taint + toleration without pairing `nodeAffinity`      | Pair taints/tolerations (to keep other workloads off) with `nodeAffinity` (to attract the intended workload onto dedicated nodes) |
| Slow 5-minute failover on unreachable nodes for stateless services | Relying on default 300s `tolerationSeconds` for `not-ready` / `unreachable`  | Lower `tolerationSeconds` on latency-sensitive stateless workloads when faster pod rescheduling is desired                        |
| Accidental eviction of critical node agents during taint rollout   | Applying a custom `NoExecute` taint without updating `DaemonSet` tolerations | Add matching `Exists` tolerations to critical `DaemonSet`s before applying `NoExecute` node taints                                |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Taints and Tolerations -- Kubernetes Documentation](https://kubernetes.io/docs/concepts/scheduling-eviction/taint-and-toleration/)
- [`Toleration` v1 API Reference -- Kubernetes Documentation](https://kubernetes.io/docs/reference/kubernetes-api/definitions/toleration-v1/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Dedicated GPU/high-memory workload lands on general nodes | Adding a `NoSchedule` taint + toleration without pairing `nodeAffinity` | Pair taints/tolerations (to keep other workloads off) with `nodeAffinity` (to attract the intended workload onto dedicated nodes) |
  | Slow 5-minute failover on unreachable nodes for stateless services | Relying on default 300s `tolerationSeconds` for `not-ready` / `unreachable` | Lower `tolerationSeconds` on latency-sensitive stateless workloads when faster pod rescheduling is desired |
  | Accidental eviction of critical node agents during taint rollout | Applying a custom `NoExecute` taint without updating `DaemonSet` tolerations | Add matching `Exists` tolerations to critical `DaemonSet`s before applying `NoExecute` node taints |
