# Research Supplement: Kubernetes KEP-4951 -- Configurable Tolerance for Horizontal Pod Autoscalers (HPA)

- **Track / Cells**: Track F (`F754-F756`)
- **Batch**: `21513-b568` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Sources**:
  - [KEP-4951: Configurable tolerance for HPA (Kubernetes Contributors)](https://www.kubernetes.dev/resources/keps/4951/)
  - [kubernetes/enhancements #4951: Configurable tolerance for Horizontal Pod Autoscalers](https://github.com/kubernetes/enhancements/issues/4951)
  - [Kubernetes v1.33 Blog: HorizontalPodAutoscaler Configurable Tolerance](https://kubernetes.io/blog/2025/04/28/kubernetes-v1-33-hpa-configurable-tolerance/)

## 1. Motivation and Problem Statement

Historically, Kubernetes Horizontal Pod Autoscaler (HPA) scaling deadband tolerance was a single cluster-wide flag on `kube-controller-manager` (`--horizontal-pod-autoscaler-tolerance`, defaulting to `0.1` / 10%). Whenever the desired-to-actual metric ratio remained within 10% of `1.0`, the HPA suppressed scaling to avoid thrashing.

For large deployments (for example, hundreds of replicas) or latency-sensitive workloads with slow pod startup, a fixed 10% cluster-wide deadband is too coarse:

- On **scale-up**, waiting for a >10% surge delays capacity additions when pods take time to initialize.
- On **scale-down**, a 10% deadband on large fleets can leave tens or hundreds of idle pods running, whereas smaller tolerances may cause oscillation if scale-down is too aggressive.

## 2. API Design (`autoscaling/v2` `HPAScalingRules`)

KEP-4951 adds an optional `tolerance` field to `HPAScalingRules` under both `spec.behavior.scaleUp` and `spec.behavior.scaleDown`:

- **Field semantics**: Minimum change from `1.0` in the desired-to-actual metrics ratio required for the HPA to act in that scaling direction.
- **Validation**: Must be greater than or equal to `0` (negative values are rejected by API validation).
- **Fallback**: When omitted on either `scaleUp` or `scaleDown`, the HPA falls back to the global `--horizontal-pod-autoscaler-tolerance` value from `kube-controller-manager`.
- **Asymmetric tuning**: Because `scaleUp` and `scaleDown` have separate `HPAScalingRules` objects, operators can configure tight scale-up sensitivity (for example, `0` or `0.02` for rapid surge response) alongside a wider scale-down deadband (for example, `0.05` or `0.15` to prevent flapping).

## 3. Feature Gate Lifecycle, Skew, and Rollback Behavior

- **Graduation progression**: Introduced as Alpha in Kubernetes v1.33 behind the `HPAConfigurableTolerance` feature gate, targeting Beta in v1.34, with no new HPA `Status` fields or Events required.
- **Version skew**:
  - A newer `kube-apiserver` accepts the `tolerance` field; an older `kube-apiserver` ignores/strips it.
  - An older `kube-controller-manager` receiving an HPA with `tolerance` set ignores the field and scales using the global cluster tolerance.
- **Safe rollback**: Reverting undesired tuning only requires updating the HPA manifest or removing the `tolerance` field, immediately restoring the cluster-wide default.
- **Observability**: Operators can inspect HPA scaling decisions and tolerance evaluation via `kubectl describe hpa` and controller logs (`Proposing desired replicas`).

## 4. Operational Takeaways for Autoscaling Policies

1. **Match tolerance to replica scale**: Expressing deadband as a fixed 10% ratio scales linearly in absolute pod count; large services benefit from smaller per-HPA tolerances.
2. **Embrace asymmetric deadbands**: Using a lower tolerance for `scaleUp` than `scaleDown` aligns controller responsiveness with asymmetric pod startup vs. shutdown cost.
