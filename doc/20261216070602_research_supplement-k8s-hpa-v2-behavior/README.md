# Research Supplement: Kubernetes `HorizontalPodAutoscaler` (`autoscaling/v2`) Behavior Controls (F316-F318)

- **Programme**: `developing-today/code#20785` (Spec-gen producer programme; NEXT FOCUS `#18437`; additive research supplements under `#21513`)
- **Track / Cells**: Track F (`F316`-`F318`)
- **Batch / Seat**: `21513-b240` (`code-producer-seat`)
- **Primary Sources**:
  - Kubernetes API Reference (`autoscaling/v2` `HorizontalPodAutoscaler`): https://kubernetes.io/docs/reference/kubernetes-api/autoscaling/horizontal-pod-autoscaler-v2/
  - KEP-853 Configurable Scale Up/Down Velocity for HPA: https://github.com/kubernetes/enhancements/blob/master/keps/sig-autoscaling/853-configurable-hpa-scale-velocity/README.md

## 1. Directional Scaling Rules (`behavior.scaleUp` / `behavior.scaleDown`)

In `autoscaling/v2`, `spec.behavior` separates scale-up and scale-down velocity controls into independent `HPAScalingRules` blocks applied after metric-based `desiredReplicas` calculation:

- **`minReplicas` / `maxReplicas`**: Bounds replica count (`minReplicas` defaults to `1`; `0` is allowed only when the `HPAScaleToZero` feature gate is enabled alongside an Object or External metric).
- **`policies`** (`HPAScalingPolicy[]`): Each policy limits change by `type: Pods` (absolute replica delta) or `type: Percent` (percentage of current replicas) within `periodSeconds` (`1` to `1800`, i.e., up to 30 minutes).
- **`selectPolicy`**: `Max` (default, allows the largest permitted change among policies), `Min` (most conservative), or `Disabled` (freezes scaling in that direction).

### Built-In Defaults

- **Default `scaleUp`**: `stabilizationWindowSeconds: 0` (immediate reaction); permits the higher of `+4 pods` or `+100%` (doubling) per window.
- **Default `scaleDown`**: `stabilizationWindowSeconds: 300` (5 minutes); permits removing up to `100%` of replicas down to `minReplicas` once stabilized.

## 2. Stabilization Windows and Metric Tolerance

- **`stabilizationWindowSeconds`** (`0` to `3600`): Prevents replica flapping during oscillating metrics by considering past recommendations over the window and selecting the **safest** value -- the **largest** recommendation when scaling down (delaying premature capacity removal) and the **smallest** recommendation when scaling up (dampening momentary spikes when set `> 0`).
- **Configurable `tolerance`**: Ratio threshold between current and desired metric values below which no replica update is issued (cluster default `10%`, i.e., `0.1`). Per-direction `tolerance` allows asymmetric sensitivity (for example, `1%` scale-up tolerance vs. `5%` scale-down tolerance on memory-bound workloads).

## 3. Spec-Gen Design Implications

1. **Asymmetric velocity for stateful/warm-cache services**: Set `scaleDown.stabilizationWindowSeconds` 3x-5x longer than `scaleUp` and cap `scaleDown.policies` (e.g., `10%` or `1` pod per `60s`-`600s`) so transient traffic lulls do not evict warm caches.
2. **Prevent rollout-induced thrashing**: Longer stabilization windows prevent HPA from reacting prematurely to temporary CPU/memory spikes during Deployment rolling updates.
