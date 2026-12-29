# Research Supplement: Kubernetes Pod Topology Spread Constraints (`maxSkew`, `minDomains`, `matchLabelKeys`)

- **Batch**: `21513-b150` (`offset-producer-seat`)
- **Track / Cells**: Track F (`F196`-`F198`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Kubernetes [Pod Topology Spread Constraints](https://kubernetes.io/docs/concepts/scheduling-eviction/topology-spread-constraints/) ([Pod v1 API Reference](https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/), [Fine-Grained Pod Topology Spread Policies](https://kubernetes.io/blog/2023/04/17/fine-grained-pod-topology-spread-features-beta/)), focusing on `maxSkew` calculation, `minDomains` autoscaling interactions, `matchLabelKeys` during rollouts, and node inclusion policies.

## 2. `maxSkew`, `whenUnsatisfiable`, and `minDomains` (`F196`)

Each `topologySpreadConstraints` entry evaluates eligible topology domains identified by `topologyKey` (such as `topology.kubernetes.io/zone` or `kubernetes.io/hostname`):

- **Skew definition (`whenUnsatisfiable: DoNotSchedule`)**: `skew = matching_pods_in_target_domain - global_minimum`, where `global_minimum` is the minimum number of matching pods in any eligible domain -- or `0` if the number of eligible domains is less than `minDomains`. A node is schedulable only if placing the pod there keeps `skew <= maxSkew` (`maxSkew` must be > 0).
- **Soft spread (`whenUnsatisfiable: ScheduleAnyway`)**: The scheduler does not block scheduling; instead it scores candidate nodes higher when they minimize skew.
- **`minDomains` (GA in v1.30; valid ONLY with `DoNotSchedule`)**: Forces `global_minimum = 0` whenever fewer than `minDomains` eligible domains exist. For example, with `minDomains: 5`, `maxSkew: 1`, and only 3 nodes currently present, 3 pods schedule (1 per node) and the remaining 2 stay `Pending` so Cluster Autoscaler provisions 2 additional nodes instead of stacking pods onto the existing 3.

## 3. Rolling Updates and `matchLabelKeys` (`F197`)

A classic pitfall with `labelSelector: {matchLabels: {app: foo}}` during a `Deployment` rolling update is that old-revision pods and new-revision pods both match `app: foo`, causing the scheduler to count dying old pods when spreading new pods and leaving the new `ReplicaSet` unevenly distributed once the old `ReplicaSet` scales to 0.

- **`matchLabelKeys: ["pod-template-hash"]`**: Instructs `kube-scheduler` to read the incoming pod's `pod-template-hash` label value and automatically AND it (`pod-template-hash in (<value>)`) with `labelSelector`. Each rollout revision is therefore spread independently without modifying the `Deployment` pod template between revisions.

## 4. `nodeAffinityPolicy` and `nodeTaintsPolicy` (`F198`)

Eligible domains are filtered according to two node-inclusion policies:

- **`nodeAffinityPolicy`** (`Honor` default | `Ignore`): Controls whether the pod's `nodeAffinity` and `nodeSelector` filter which nodes/domains count toward the skew calculation.
- **`nodeTaintsPolicy`** (`Ignore` default for backwards compatibility | `Honor`): When left at `Ignore`, a topology domain whose nodes carry untolerated taints is STILL counted as having 0 matching pods (`global_minimum = 0`), which can unexpectedly block `DoNotSchedule` pods from scaling past `maxSkew` on the remaining healthy/untainted domains. Setting `nodeTaintsPolicy: Honor` excludes untolerated tainted nodes from eligible domains.

## 5. Actionable Engineering & Lint Takeaways

1. **Recommend `matchLabelKeys: ["pod-template-hash"]` on `Deployment` spread constraints**: Prevent post-rollout zone imbalance caused by counting terminating old-revision pods.
2. **Validate `minDomains` pairing with `whenUnsatisfiable: DoNotSchedule`**: Reject manifests specifying `minDomains` alongside `ScheduleAnyway` (invalid API combination).
3. **Audit `nodeTaintsPolicy` in clusters with tainted node pools**: Explicitly set `nodeTaintsPolicy: Honor` when GPU/dedicated/spot node pools carry taints that general workloads do not tolerate.

## 6. References

- [Kubernetes Documentation: Pod Topology Spread Constraints](https://kubernetes.io/docs/concepts/scheduling-eviction/topology-spread-constraints/)
- [Kubernetes API Reference: Pod v1](https://kubernetes.io/docs/reference/kubernetes-api/core/pod-v1/)
- [Kubernetes Blog: Fine-Grained Pod Topology Spread Policies](https://kubernetes.io/blog/2023/04/17/fine-grained-pod-topology-spread-features-beta/)
