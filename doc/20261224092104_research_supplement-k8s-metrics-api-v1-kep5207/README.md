# Kubernetes KEP-5207: `metrics.k8s.io/v1` Resource Metrics API Graduation

- **Track / Cells**: Track F (`F826-F828`)
- **Batch**: `21513-b625`
- **Primary Sources**:
  - [KEP-5207: `metrics.k8s.io` API Definition (SIG Instrumentation)](https://www.kubernetes.dev/resources/keps/5207/)
  - [Kubernetes v1.37 Blog: Metrics API Graduates to Stable](https://kubernetes.io/blog/2026/08/27/kubernetes-v1-37-metrics-api-ga/)

## Overview

KEP-5207 graduates the Kubernetes resource Metrics API (`metrics.k8s.io`) to Stable (`v1`) in Kubernetes 1.37 after remaining in `v1beta1` since Kubernetes 1.8 (originally introduced as alpha in 1.6). The API exposes live CPU and memory usage for cluster nodes and pods, powering core components such as the HorizontalPodAutoscaler (`pkg/controller/podautoscaler`) and `kubectl top`.

## API Surface and Compatibility

- **Resource types**:
  - `NodeMetrics` (`/apis/metrics.k8s.io/v1/nodes` and `/apis/metrics.k8s.io/v1/nodes/{name}`)
  - `PodMetrics` (`/apis/metrics.k8s.io/v1/namespaces/{ns}/pods` and `/apis/metrics.k8s.io/v1/namespaces/{ns}/pods/{name}`), including per-container usage via `ContainerMetrics`.
- **Schema parity**: `v1` is field-for-field identical to `v1beta1` (differing only in the API version string), ensuring a non-breaking graduation with no data migration.
- **Dual-serving transition**: Add-on implementations (such as `metrics-server`) register both `v1.metrics.k8s.io` and `v1beta1.metrics.k8s.io` `APIService` objects simultaneously. Graduating `v1` deprecates `v1beta1`, which continues to be served for at least 3 releases / 9 months under the Kubernetes deprecation policy before removal.

## Upgrade, Verification, and Rollback

1. **Upgrade verification**: Confirm both `APIService` objects report `Available=True`, `kubectl get --raw /apis/metrics.k8s.io/` advertises both versions, `kubectl get --raw /apis/metrics.k8s.io/v1/nodes` returns data, HPAs maintain `ScalingActive=True`, and `kubectl top` succeeds.
2. **Symmetric rollback**: Removing the `v1.metrics.k8s.io` `APIService` registration cleanly reverts callers to `v1beta1` with zero data loss.

## Relevance to `developing-today/code`

Documents the stable `metrics.k8s.io/v1` endpoints, `APIService` dual-registration rollout, and non-breaking migration guidance for Kubernetes autoscaling and telemetry clients.
