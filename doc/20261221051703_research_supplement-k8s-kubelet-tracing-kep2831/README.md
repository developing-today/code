# Research Supplement: Kubernetes KEP-2831 -- Kubelet OpenTelemetry Tracing

- **Batch**: `21513-b476` (`code-producer-seat`, Track F: `F631-F633`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - KEP-2831: Kubelet Tracing: https://github.com/kubernetes/enhancements/blob/master/keps/sig-instrumentation/2831-kubelet-tracing/README.md
  - Tracking Issue (`kubernetes/enhancements#2831`): https://github.com/kubernetes/enhancements/issues/2831

## Overview

KEP-2831 instruments the Kubernetes `kubelet` with OpenTelemetry libraries and OTLP export under the `KubeletTracing` feature gate (Alpha in v1.25, Beta in v1.27, Stable/GA in v1.34). It brings distributed tracing to node-level operations in alignment with API Server tracing, without replacing existing logs or metrics.

## Architecture and Span Coverage

1. **Connected Traces Across CRI**: Context is plumbed between the API Server, `kubelet`, and the Container Runtime Interface (CRI) so end-to-end latency and timeout failures produce connected nested spans rather than disconnected fragments.
2. **Instrumented Paths**:
   - **Sync Loops**: Top-level traces for kubelet-initiated work including `syncPod`, eviction manager, and garbage collection routines.
   - **Incoming Requests**: `exec`, `attach`, `port-forward`, metrics endpoints, and `podresources`.
   - **Outgoing Calls**: CRI container start/stop/create/remove, volume plugin attachment/mounting, CNI, CSI, device plugins, and Kubernetes API calls.
3. **Sampling and OTLP Behavior**:
   - With `TracingConfiguration` sampling rate set to `0` (default), `kubelet` initiates an OTLP connection, propagates trace context normally, and emits spans only when an incoming trace context has the sampled flag set.
   - With sampling rate `> 0`, `kubelet` generates spans at the configured rate or whenever incoming context is sampled.

## Relevance to `developing-today/code`

- **Node-Level Latency Triage**: Tracing across API Server -> Kubelet -> CRI isolates whether pod startup, `exec`, or volume mount delays originate in scheduling, kubelet sync loops, or the container runtime.
- **Zero-Overhead Default Propagation**: Using `samplingRatePerMillion: 0` lets production clusters honor upstream sampled trace contexts on demand without emitting high-volume background spans.
