# Research Supplement: Kubernetes KEP-2021 -- HPA Scale-to-Zero (`HPAScaleToZero`)

- **Track / Cells**: Track F (`F835-F837`)
- **Batch**: `21513-b632` (`offset-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://github.com/kubernetes/enhancements/blob/master/keps/sig-autoscaling/2021-scale-from-zero/README.md
- **Additional Reference**: https://kubernetes.io/blog/2026/09/02/kubernetes-v1-37-hpa-scale-to-zero-beta/

## Overview

Kubernetes KEP-2021 (`HPAScaleToZero`) extends `HorizontalPodAutoscaler` (`autoscaling/v2`) to scale workloads down to zero replicas when idle and back up from zero when demand returns. After remaining in Alpha from Kubernetes v1.16 through v1.36, `HPAScaleToZero` graduated to Beta and enabled-by-default in Kubernetes v1.37 on both `kube-apiserver` and `kube-controller-manager`.

## Metric Eligibility and API Validation

- Setting `spec.minReplicas: 0` requires at least one `Object` or `External` metric in `spec.metrics`.
- `kube-apiserver` rejects HPAs configured with `minReplicas: 0` that rely solely on Pod-scoped resource metrics (such as CPU or memory), because zero running Pods produce no Pod metrics to trigger scale-up.
- Queue consumers and batch processors are primary beneficiaries, since external queue depth metrics remain readable while zero worker Pods are running; HTTP request-driven services still require a separate request-buffering layer to absorb cold-start latency.

## Distinguishing Automatic Scale-to-Zero from Manual Pause

- Historically, manually scaling a target workload to zero paused HPA reconciliation. To preserve that semantics, Kubernetes v1.36 introduced the `ScaledToZero` status condition on the HPA.
- When the HPA controller scales a workload from `>= 1` replicas to `0`, it records `ScaledToZero=True`. When demand returns and the controller scales the workload back up, it transitions the condition to `ScaledToZero=False` (reason `NotScaledToZero`).
- A workload sitting at zero replicas without `ScaledToZero=True` is treated as manually paused and is not woken by the HPA.
- Standard downscale stabilization windows (default 300 seconds) still apply before removing the final replica. If the metrics adapter fails while scaled to zero, the HPA reports `ScalingActive=False` (for example `FailedGetExternalMetric`).
- Before disabling the feature gate or rolling back to a version without condition-based tracking, operators must raise `minReplicas` to `>= 1` and scale any zero-replica targets up to at least one replica.
