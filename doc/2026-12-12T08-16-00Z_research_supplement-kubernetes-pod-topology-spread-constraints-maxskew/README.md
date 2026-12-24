# Track F Supplement (F67-F69): Kubernetes Pod Topology Spread Constraints -- maxSkew, minDomains & Policies

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track F (Linux, Containers, Kubernetes & Runtime Infrastructure) -- `F67`, `F68`, `F69`
- **Created**: 2026-12-12T08:16:00Z

## 1. Scope & Motivation

Classic `podAntiAffinity` rules force an all-or-nothing choice between strict
one-pod-per-domain placement (which caps replica counts at the number of zones)
and soft preferences (which cannot bound imbalance). Kubernetes
`topologySpreadConstraints` express precise numeric balance (`maxSkew`) across
availability zones, nodes, or regions, while coordinating with autoscalers and
taints/affinities.

## 2. Core Fields & Scheduling Semantics (`F67`)

| Field                                         | Semantics                                                                                                                   | Key Detail                                                                                                                                                                                 |
| --------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| **`topologyKey`**                             | Node label defining failure domains (e.g., `topology.kubernetes.io/zone`, `kubernetes.io/hostname`)                         | Nodes sharing the same label value belong to one topology domain                                                                                                                           |
| **`maxSkew`** (`> 0`)                         | Maximum permitted difference between matching pod count in the target domain and the global minimum across eligible domains | Example: across 3 zones, `2-1-1` satisfies `maxSkew: 1`, whereas `3-1-0` violates it                                                                                                       |
| **`whenUnsatisfiable`**                       | `DoNotSchedule` (hard filter, default) vs. `ScheduleAnyway` (soft scoring preference)                                       | `DoNotSchedule` leaves pods `Pending` until capacity exists; `ScheduleAnyway` minimizes skew without blocking rollout                                                                      |
| **`minDomains`** (GA in Kubernetes 1.30)      | Minimum number of eligible domains required (valid only with `DoNotSchedule`)                                               | If eligible domains `< minDomains`, global minimum is treated as `0`, forcing Cluster Autoscaler / Karpenter to provision nodes in new zones instead of packing all replicas into one zone |
| **`nodeAffinityPolicy` / `nodeTaintsPolicy`** | `Honor` vs. `Ignore` when computing eligible domains                                                                        | Controls whether nodes excluded by pod nodeAffinity or untolerated taints still count as empty eligible domains                                                                            |

Primary references:

- Kubernetes Documentation -- Pod Topology Spread Constraints: https://kubernetes.io/docs/concepts/scheduling-eviction/topology-spread-constraints/

## 3. Common Multi-AZ Rollout Pitfalls (`F68`)

- **RollingUpdate Skew Deadlocks**: During a `RollingUpdate`, `labelSelector`
  matches BOTH old and new ReplicaSet pods unless `matchLabelKeys: [pod-template-hash]`
  is configured. Without it, old pods can pin `maxSkew` calculations and stall
  new pods in `Pending` under `DoNotSchedule`.
- **Single-Zone Autoscaler Collapse Without `minDomains`**: If a cluster starts
  with nodes in only 1 zone and `minDomains` is omitted (defaults to `1`), the
  scheduler happily stacks all replicas in that single zone with skew `0`.
- **Cluster-Wide Defaults vs. Pod-Spec Overrides**: `KubeSchedulerConfiguration`
  can define `defaultConstraints` (e.g., zone + hostname with `ScheduleAnyway`),
  which apply only when a Pod specifies no `topologySpreadConstraints` of its own.

## 4. Scheduling Guidelines for ID (`F69`)

1. **Combine Zone-Level `DoNotSchedule` (`minDomains: 3`) with Hostname-Level
   `ScheduleAnyway`**: Guarantee multi-AZ resilience (`maxSkew: 1` on
   `topology.kubernetes.io/zone`) while spreading across nodes best-effort so
   small node pools do not deadlock.
2. **Pair `DoNotSchedule` Spread Constraints with `PodDisruptionBudget` and
   `matchLabelKeys`**: Scope skew calculations cleanly across rollouts so
   canary/surge pods do not block scheduling.
3. **Audit `nodeTaintsPolicy` for Dedicated Node Pools**: Set `nodeTaintsPolicy: Honor`
   when workloads target tainted pools so untolerated general-purpose zones do
   not artificially hold the global minimum at `0`.
