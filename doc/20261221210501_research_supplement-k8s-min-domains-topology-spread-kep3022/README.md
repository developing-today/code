# Research Supplement: Kubernetes KEP-3022 -- `minDomains` in Pod Topology Spread

- **Batch / Cell**: `21513-b508` / Track F (`F673-F675`)
- **Primary Reference**: Kubernetes Enhancement Proposal KEP-3022: Min Domains in Pod Topology Spread (`https://github.com/kubernetes/enhancements/tree/master/keps/sig-scheduling/3022-min-domains-in-pod-topology-spread`) and Kubernetes Pod Topology Spread Constraints (`https://kubernetes.io/docs/concepts/scheduling-eviction/topology-spread-constraints/`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Problem Statement and Motivation

By default, `PodTopologySpread` computes `globalMinimum` (the minimum count of matching Pods across eligible topology domains) **only over domains that currently have at least one eligible node**. In autoscaled clusters where an availability zone has temporarily scaled down to 0 nodes, `kube-scheduler` sees only 1 active zone (say `zone-a`), computes `globalMinimum = N` inside `zone-a`, and schedules all new replicas onto `zone-a` with `skew = 0` -- defeating multi-zone high availability and never leaving Pods `Pending` for Cluster Autoscaler to provision nodes in `zone-b` or `zone-c`.

## 2. `minDomains` Semantics and API Validation

KEP-3022 adds an optional `minDomains` (`*int32`) field to `corev1.TopologySpreadConstraint`:

```yaml
topologySpreadConstraints:
  - maxSkew: 1
    minDomains: 3
    topologyKey: topology.kubernetes.io/zone
    whenUnsatisfiable: DoNotSchedule
    labelSelector:
      matchLabels:
        app: web
```

- **Effective minimum calculation**: If the number of eligible topology domains with matching nodes is **less than `minDomains`**, `kube-scheduler` treats the missing domains as existing with `0` matching Pods, forcing `globalMinimum = 0`.
- **Autoscaler trigger**: Once `zone-a` reaches `maxSkew` replicas (e.g., 1 replica when `maxSkew: 1`), the next replica cannot fit in `zone-a` without violating `skew = (1 + 1) - 0 = 2 > maxSkew`. It remains `Pending`, prompting Cluster Autoscaler to scale up a node in another zone.
- **Validation constraints**:
  - `minDomains` MUST be `>= 1` when specified.
  - `minDomains` is ONLY allowed when `whenUnsatisfiable: DoNotSchedule` (rejected by API validation if paired with `ScheduleAnyway`).

## 3. Graduation Timeline and Operational Notes

- **Graduation**: Alpha in Kubernetes v1.24 (`MinDomainsInPodTopologySpread` feature gate), Beta (enabled by default) in v1.25, and Stable (GA) in v1.30.
- **Operational pitfall**: Do not set `minDomains` higher than the maximum number of distinct topology domains your cluster (or Cluster Autoscaler node-group configuration) can actually provision, or excess replicas will remain permanently `Pending`.
