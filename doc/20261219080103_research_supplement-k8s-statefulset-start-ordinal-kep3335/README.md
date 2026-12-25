# Research Supplement: Kubernetes KEP-3335 -- StatefulSet Start Ordinal

- Track: Track F (`F511-F513`)
- Batch: `21513-b386`
- Primary Source: Kubernetes Enhancements KEP-3335 (`sig-apps`, `sig-multicluster`, `sig-storage`), _Allow StatefulSet to control start replica ordinal numbering_ (Alpha v1.26, Beta v1.27, Stable v1.31; feature gate `StatefulSetStartOrdinal`).
- Reference URL: https://github.com/kubernetes/enhancements/issues/3335
- Official Blog Walkthrough: https://kubernetes.io/blog/2023/04/28/statefulset-start-ordinal/

## 1. Motivation and API Surface

Historically, a `StatefulSet` with `N` replicas always assigned Pod ordinals from `0` to `N-1`. Migrating a stateful workload between Kubernetes clusters without scaling to zero forced operators to resort to error-prone manual Pod deletion or give up StatefulSet self-healing.

KEP-3335 introduces `.spec.ordinals.start` (an arbitrary non-negative integer, default `0`). A `StatefulSet` with `start = k` and `replicas = r` manages the contiguous ordinal slice `{k, k+1, ..., k+r-1}`.

## 2. Cross-Cluster Migration Pattern

By pairing two clusters that share flat pod-to-pod networking and accessible storage:

1. A source cluster runs replicas `{0 .. k-1}` while a destination cluster runs the complementary slice `{k .. N-1}` via `.spec.ordinals.start: k`.
2. Operators incrementally shift `k` across clusters while preserving **at-most-one** Pod identity semantics, controller self-healing, and standard RollingUpdate behavior without full-cluster downtime.

## 3. Lifecycle and Observability

- **Graduation**: Alpha in Kubernetes v1.26, Beta (default `true`) in v1.27, and Stable/GA in v1.31 (feature gate removed in v1.31 docs).
- **Metrics**: `kube-state-metrics` exposes `kube_statefulset_ordinals_start` (promoted from `ALPHA` to `STABLE` alongside v1.31 GA) so monitoring and migration automation can track active ordinal slices.
- Primary Source: Kubernetes Enhancements KEP-3335 (`sig-apps`, `sig-multicluster`, `sig-storage`), *Allow StatefulSet to control start replica ordinal numbering* (Alpha v1.26, Beta v1.27, Stable v1.31; feature gate `StatefulSetStartOrdinal`).
