# Research Supplement: Kubernetes Pod Topology Spread Constraints (F313-F315)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track F (`F313`-`F315`)
- **Batch / Seat**: `21513-b238` (`code-producer-seat`)
- **Primary Sources**:
  - Kubernetes Documentation -- Pod Topology Spread Constraints: https://kubernetes.io/docs/concepts/scheduling-eviction/topology-spread-constraints/
  - Kubernetes Blog -- Fine-Grained Pod Topology Spread Policies: https://kubernetes.io/blog/2023/04/17/fine-grained-pod-topology-spread-features-beta/

## 1. Core Fields and Skew Calculation

Pod Topology Spread Constraints distribute matching Pods evenly across failure domains (such as zones `topology.kubernetes.io/zone` or nodes `kubernetes.io/hostname`) even when replica count exceeds domain count, whereas Pod anti-affinity only prevents co-location.

- **`topologyKey`**: Node label key defining topology domains (each distinct `<key, value>` pair is one domain).
- **`labelSelector`**: Selects which Pods are counted per domain when computing skew.
- **`maxSkew`** (integer `> 0`): Maximum permitted difference between the number of matching Pods in the target domain and the global minimum across eligible domains.
- **`whenUnsatisfiable`**:
  - `DoNotSchedule` (default): Hard constraint; leaves Pods `Pending` if scheduling would exceed `maxSkew`.
  - `ScheduleAnyway`: Soft constraint; still schedules the Pod while prioritizing domains that minimize skew.

## 2. Fine-Grained Controls: `minDomains`, `matchLabelKeys`, and Node Inclusion Policies

- **`minDomains`** (optional, integer `> 0`, valid only with `whenUnsatisfiable: DoNotSchedule`): Defines the minimum number of eligible topology domains required. When fewer than `minDomains` eligible domains exist, `kube-scheduler` treats the global minimum as `0`, keeping excess Pods `Pending` (which can trigger Cluster Autoscaler to provision nodes in additional domains) until at least `minDomains` domains are present.
- **`matchLabelKeys`**: List of Pod label keys (commonly `["pod-template-hash"]`) whose values from the incoming Pod are implicitly ANDed into `labelSelector`. During rolling updates, this prevents old ReplicaSet Pods from skewing placement of the new revision.
- **`nodeAffinityPolicy` and `nodeTaintsPolicy`** (`Honor` | `Ignore`): Control whether nodes excluded by Pod node affinity or untolerated node taints are counted as eligible domains during skew calculation. For backward compatibility, `nodeTaintsPolicy` defaults to `Ignore` unless explicitly set to `Honor`.

## 3. Cluster-Level Defaults and Post-Scheduling Drift

- **Cluster defaults**: `KubeSchedulerConfiguration` (`PodTopologySpread` plugin `defaultConstraints`) applies only to Pods that omit `topologySpreadConstraints` and belong to a Service, ReplicaSet, StatefulSet, or ReplicationController. Built-in `defaultingType: System` defaults are zone `maxSkew: 5` and hostname `maxSkew: 3`, both with `ScheduleAnyway`.
- **Scheduling-time only**: Constraints are enforced only when placing new Pods; scale-downs or node failures can leave existing Pods skewed until a Descheduler (`RemovePodsViolatingTopologySpreadConstraint`) rebalances them.

## 4. Spec-Gen Design Implications

1. **Rollout-safe HA manifests**: Generated Deployment specs using `topologySpreadConstraints` should include `matchLabelKeys: [pod-template-hash]` so rolling upgrades spread new replicas cleanly across zones.
2. **Taint-aware multi-pool clusters**: When dedicated tainted node pools exist, explicitly set `nodeTaintsPolicy: Honor` so tainted pools do not artificially pull the global minimum to zero and stall scheduling under `DoNotSchedule`.
3. **Hard vs. soft fallback**: Pair `whenUnsatisfiable: DoNotSchedule` with `minDomains` only when autoscaling or fixed multi-zone capacity is guaranteed; otherwise prefer `ScheduleAnyway` for non-critical tiers.
