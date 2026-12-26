# Kubernetes `HorizontalPodAutoscaler` (`autoscaling/v2`): Multi-Metric Scaling and Behavior Rules

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b215` / Track F (`F283`-`F285`)
- **Primary References**:
  - Kubernetes API Reference: `HorizontalPodAutoscaler` `autoscaling/v2` (`https://kubernetes.io/docs/reference/kubernetes-api/autoscaling/horizontal-pod-autoscaler-v2/`).
  - Kubernetes Documentation: _Horizontal Pod Autoscaling_ (`https://kubernetes.io/docs/concepts/workloads/autoscaling/horizontal-pod-autoscale/`).

## 1. Control Loop and Multi-Metric Evaluation

`HorizontalPodAutoscaler` (`autoscaling/v2`) manages the `replicas` count of any workload implementing the `scale` subresource (such as `Deployment` or `ReplicaSet`) via an intermittent control loop.

- **Metric Sources (`spec.metrics[]`)**: Supports `Resource`, `ContainerResource`, `Pods` (per-pod metric averaged across pods), `Object` (single Kubernetes object metric, optionally averaged per pod), and `External` (global non-Kubernetes metric, optionally averaged per pod).
- **Desired Replica Formula**: For each configured metric, the controller computes a proposed replica count proportional to `currentMetricValue / targetMetricValue * currentReplicas` and selects the **maximum** recommendation across all metrics (clamped to `[minReplicas, maxReplicas]`).
- **Scale-to-Zero Pause Rule**: If a target workload's desired replicas is manually set to `0` while HPA `minReplicas > 0`, the HPA stops scaling it and sets the `ScalingActive` condition to `False` until reactivated.

## 2. Scaling Behavior (`spec.behavior.scaleUp` / `scaleDown`)

`HPAScalingRules` prevent replica thrashing/flapping after metric evaluation:

1. **`stabilizationWindowSeconds` (`0`-`3600`)**: Smooths recommendations by selecting the safest recommendation observed within the window.
   - Default `scaleUp`: `0` (immediate scale-up).
   - Default `scaleDown`: `300` (5-minute window; picks the highest recommendation in the last 300s).
2. **`policies` & `selectPolicy` (default `Max`)**: Caps scaling velocity per period (default `scaleUp` allows up to 4 pods or 100% of current replicas every 15 seconds, whichever is larger).
3. **`tolerance`**: Configurable metric-ratio deadband ignoring minor fluctuations around the target value.
4. **Pod Readiness Initialization**: Cluster-wide controller flags such as `--horizontal-pod-autoscaler-cpu-initialization-period` (default 5 minutes) prevent rapidly toggling startup pods from distorting CPU averages.

## 3. Spec-Gen and Verification Implications

- Autoscaling specs should explicitly define both `scaleUp` and `scaleDown` stabilization windows, verify maximum-across-metrics precedence when combining CPU with custom `Pods`/`External` metrics, and test manual scale-to-zero `ScalingActive=False` behavior.
  - Kubernetes Documentation: _Horizontal Pod Autoscaling_ (`https://kubernetes.io/docs/concepts/workloads/autoscaling/horizontal-pod-autoscale/`).
