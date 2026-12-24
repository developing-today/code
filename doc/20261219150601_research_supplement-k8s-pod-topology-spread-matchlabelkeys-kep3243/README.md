# Research Supplement: Kubernetes KEP-3243 -- Respect PodTopologySpread After Rolling Upgrades

- **Batch**: `21513-b400` (Track F, cells `F529-F531`)
- **Primary Sources**:
  - Kubernetes Enhancements KEP-3243: <https://github.com/kubernetes/enhancements/blob/master/keps/sig-scheduling/3243-respect-pod-topology-spread-after-rolling-upgrades/README.md>
  - KEP-3243 Tracking Issue (`sig-scheduling`): <https://github.com/kubernetes/enhancements/issues/3243>

## 1. Motivation and `matchLabelKeys` Semantics

During a Deployment rolling upgrade, old and new ReplicaSet pods coexist. Without revision-scoped grouping, `PodTopologySpread` calculates topology skew across pods from all revisions combined, which can leave the new revision skewed (for example, `5/4/3` instead of `4/4/4`) once the old pods terminate.

KEP-3243 adds `matchLabelKeys` to `TopologySpreadConstraint`. Users list label keys (typically `pod-template-hash` maintained by the Deployment controller, or a custom grouping key) rather than hardcoded values. Under the v1.34 selector-merge design (`MatchLabelKeysInPodTopologySpreadSelectorMerge`, aligned with `PodAffinity`'s `matchLabelKeys`), `kube-apiserver` resolves each listed key's value from the incoming pod and merges those key-value pairs into the constraint's `labelSelector`, while `kube-scheduler` handles `matchLabelKeys` specified in cluster-level default constraints.

## 2. Lifecycle, Caveats, and Observability

- **Feature Milestones**: Introduced as Alpha in Kubernetes v1.25 (`MatchLabelKeysInPodTopologySpread`), graduated to Beta in v1.27, and updated in 2025 (v1.34) with `MatchLabelKeysInPodTopologySpreadSelectorMerge` for API-server selector merging and a safe upgrade path across version skew.
- **Disabling & Opt-Out**: Pods created while the feature is enabled retain `matchLabelKeys` and the merged `labelSelector` even after disabling the feature gate; users opt out per workload by omitting `matchLabelKeys`. Custom keys must not collide across unrelated workloads.
- **SLO Diagnostics**: Monitor `plugin_execution_duration_seconds{plugin="PodTopologySpread"}` (watching for p90 regressions above 100ms) and `schedule_attempts_total{result="error|unschedulable"}` alongside pod scheduling events.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the KEP-3243 URLs resolve.
