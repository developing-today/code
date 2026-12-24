# Research Supplement: Kubernetes `PodTopologySpreadConstraints` -- Skew, `minDomains`, & Rollouts

- **Batch**: `21513-b186` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F244`-`F246`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Kubernetes Documentation: Pod Topology Spread Constraints](https://kubernetes.io/docs/concepts/scheduling-eviction/topology-spread-constraints/), [Kubernetes 1.27: Fine-Grained Pod Topology Spread Policies](https://kubernetes.io/blog/2023/04/17/fine-grained-pod-topology-spread-features-beta/), and [Kubernetes Recipes: `topologySpreadConstraints` Patterns](https://kubernetes.recipes/recipes/deployments/pod-topology-constraints/), detailing how `kube-scheduler` balances pods across zones, racks, and nodes.

## 2. Core Mechanics: `maxSkew`, `whenUnsatisfiable`, & `minDomains` (`F244`)

- **`maxSkew` & `topologyKey`**: Groups nodes sharing identical values of `topologyKey` (such as `topology.kubernetes.io/zone` or `kubernetes.io/hostname`) into domains and bounds `pods_in_domain - global_minimum <= maxSkew`.
- **`DoNotSchedule` vs `ScheduleAnyway`**: `DoNotSchedule` (default) enforces `maxSkew` as a hard filter and leaves pods `Pending` if violated; `ScheduleAnyway` schedules the pod while scoring nodes to minimize skew.
- **`minDomains` (valid only with `DoNotSchedule`)**: Requires at least `minDomains` eligible topology domains; if fewer eligible domains exist, the scheduler treats `global_minimum` as `0`, keeping excess pods `Pending` so a Cluster Autoscaler can provision nodes in additional domains.

## 3. Taints & Rolling-Update Interactions (`F245`)

- **`nodeTaintsPolicy: Honor` vs default `Ignore`**: By default (`Ignore`), `kube-scheduler` counts nodes with untolerated taints as eligible domains with 0 matching pods, which can leave pods stuck `Pending` under `DoNotSchedule`. Setting `nodeTaintsPolicy: Honor` excludes tainted nodes the pod cannot tolerate from skew calculations.
- **`matchLabelKeys: [pod-template-hash]`**: Without `matchLabelKeys`, old and new ReplicaSet pods during a rolling update share the same `labelSelector` count, allowing newly created pods to clump into a single zone while old pods occupy others. Adding `matchLabelKeys: [pod-template-hash]` tells the scheduler to scope spread independently per Deployment revision.

## 4. Scheduling-Time Only & Descheduler Pairing (`F246`)

- **No continuous rebalancing**: Topology spread constraints are evaluated strictly at pod scheduling time. After node failures, scale-downs, or zone drains, existing pods can remain unevenly distributed until rebalanced by the Kubernetes Descheduler (`RemovePodsViolatingTopologySpreadConstraint`).

## 5. Actionable Engineering Takeaways

1. **Always add `matchLabelKeys: [pod-template-hash]` on Deployment `topologySpreadConstraints`**: Prevents rolling updates from concentrating new-revision pods in a single availability zone.
2. **Set `nodeTaintsPolicy: Honor` alongside `whenUnsatisfiable: DoNotSchedule`**: Avoids phantom empty domains created by dedicated or cordoned/tainted node pools.
3. **Pair hard zone spread with soft hostname spread (or Descheduler)**: Balances availability guarantees against autoscaler responsiveness during partial zone capacity shortages.

## 6. References

- [Kubernetes Docs: Pod Topology Spread Constraints](https://kubernetes.io/docs/concepts/scheduling-eviction/topology-spread-constraints/)
- [Kubernetes Blog: Fine-Grained Pod Topology Spread Features (`minDomains`, `nodeTaintsPolicy`, `matchLabelKeys`)](https://kubernetes.io/blog/2023/04/17/fine-grained-pod-topology-spread-features-beta/)
- [Kubernetes Recipes: `topologySpreadConstraints` Reference & Examples](https://kubernetes.recipes/recipes/deployments/pod-topology-constraints/)
