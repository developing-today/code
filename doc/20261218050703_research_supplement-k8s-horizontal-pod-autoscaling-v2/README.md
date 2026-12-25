# Kubernetes Horizontal Pod Autoscaling (`autoscaling/v2`)

Refs #21513, #18437, #20785

## Primary Sources

- [Kubernetes Documentation: Horizontal Pod Autoscaling](https://kubernetes.io/docs/concepts/workloads/autoscaling/horizontal-pod-autoscale/)
- [Kubernetes API Reference: HorizontalPodAutoscaler (`autoscaling/v2`)](https://kubernetes.io/docs/reference/kubernetes-api/autoscaling/horizontal-pod-autoscaler-v2/)

## Scaling Model & Multi-Metric Evaluation

`HorizontalPodAutoscaler` (`autoscaling/v2`) manages the `replicas` field of any target implementing the `scale` subresource (such as a `Deployment` or `StatefulSet`) between `minReplicas` (default `1`) and `maxReplicas`.

- **Metric types**: Supports resource metrics (`Utilization` as percentage of requested resources, or `AverageValue`), `Pods` custom metrics (`AverageValue`), `Object` metrics (describing another object in the same namespace), and `External` metrics. Prefer custom metrics over external metrics when possible because the custom metrics API is easier to scope and secure.
- **Multi-metric arbitration**: When multiple metrics are configured, the HPA controller computes a proposed replica count for each metric independently and selects the **maximum** recommended replica count (clamped to `[minReplicas, maxReplicas]`).

## Behavior Rules, Flapping Control & Defaults

`spec.behavior` (`scaleUp` and `scaleDown`) controls scaling velocity and prevents thrashing/flapping:

- **Scaling policies (`policies`)**: Each rule specifies `type` (`Pods` or `Percent`), `value`, and `periodSeconds` (`1` to `1800`).
- **`selectPolicy`**: `Max` (default, allows largest change), `Min` (allows smallest change), or `Disabled` (completely disables scaling in that direction).
- **`stabilizationWindowSeconds`** (`0` to `3600`): Considers past recommendations over the window to avoid premature oscillation.
  - Default **`scaleDown`**: `300` seconds (5 minutes, rolling maximum of past recommendations; cluster-wide default also configurable via `--horizontal-pod-autoscaler-downscale-stabilization`).
  - Default **`scaleUp`**: `0` seconds (immediate scale-up; default policies allow adding at most `4` pods or `100%` of current replicas per `15`/`60`s window depending on rule configuration).
- **`tolerance`**: Ratio threshold below which small metric fluctuations do not trigger a scale update (cluster-wide default `10%`, overridable per direction in `HPAScalingRules`).

## Scale-to-Zero & Manual Deactivation

- If a target's desired replica count is manually set to `0` while the HPA's `minReplicas > 0`, the HPA stops adjusting the target and sets its `ScalingActive` condition to `False` until reactivated.
- `ScalingLimited` indicates that the calculated desired scale was clamped by `minReplicas` or `maxReplicas`.
