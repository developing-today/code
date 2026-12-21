# Research Supplement: OpenTelemetry Collector `loadbalancingexporter`

- **Batch**: `21513-b218` (`offset-producer-seat`)
- **Track / Tasks**: Track G (`G286`, `G287`, `G288`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib, `exporter/loadbalancingexporter/README.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/exporter/loadbalancingexporter/README.md
  - OpenTelemetry Collector Documentation, _Gateway deployment pattern_: https://opentelemetry.io/docs/collector/deploy/gateway/

## 1. Consistent-Hashing Architecture and Routing Keys (G286)

The `loadbalancingexporter` runs on a first-tier OpenTelemetry Collector layer to deterministically distribute telemetry across a pool of second-tier gateway Collectors. Because all first-tier instances share the same consistent hashing ring over an identical resolved backend list, multiple first-tier replicas can run in parallel without a single point of failure while still landing related spans on the same downstream Collector.

### Supported `routing_key` Modes

| `routing_key` Value | Hash Input                        | Primary Use Case                                                                                                                                                |
| :------------------ | :-------------------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `traceID`           | Trace ID of each span             | Tail-based sampling (`tailsamplingprocessor`), where every span of a trace must reach the same second-tier Collector.                                           |
| `service`           | `service.name` resource attribute | Service-scoped aggregations such as `spanmetricsconnector`, keeping all spans of a service on one Collector for accurate counters and single-writer discipline. |
| `attributes`        | Configured `routing_attributes`   | Tenant, namespace, or custom resource-attribute affinity (for example, `k8s.namespace.name`).                                                                   |

The exporter's `protocol.otlp` subkey configures the OTLP exporter template used for every backend; its `endpoint` field must not be set manually because the load balancer overrides it per resolved backend.

## 2. Backend Resolvers and Discovery Semantics (G287)

The `resolver` block accepts exactly one discovery backend (`static`, `dns`, `k8s`, or `aws_cloud_map`); specifying multiple resolvers raises `errMultipleResolversProvided`.

- **`static`**: Manually enumerates fixed backend hostnames/ports; produces a static ring with zero periodic discovery churn.
- **`dns`**: Periodically resolves `hostname` (commonly a Kubernetes Headless Service with `clusterIP: None`) to backend IP addresses. Optional parameters include:
  - `port`: Target OTLP port (defaults to `4317`).
  - `interval`: Resolution polling interval in Go duration syntax (defaults to `5s`).
  - `timeout`: Resolution timeout in Go duration syntax (defaults to `1s`).
  - Intermediate DNS caches between the Collector and authoritative DNS affect how quickly ring membership converges after scaling events.
- **`k8s` and `aws_cloud_map`**: Query Kubernetes Service endpoints or AWS Cloud Map directly to avoid DNS TTL lag.

## 3. Self-Telemetry Metrics and Operational Invariants (G288)

The `loadbalancingexporter` emits internal metrics for diagnosing ring churn and downstream health:

- `otelcol_loadbalancer_num_resolutions`: Total resolver runs tagged by `resolver` and `success=true|false` (always `1` with `success=true` for `static`).
- `otelcol_loadbalancer_num_backends`: Current backend count in the hash ring.
- `otelcol_loadbalancer_num_backend_updates`: Count of resolutions that changed the backend list and triggered a ring rebalance. Spurious increases when backend IPs are unchanged indicate a resolver or DNS ordering issue.
- `otelcol_loadbalancer_backend_latency`: Export latency per backend endpoint.
- `otelcol_loadbalancer_backend_outcome`: Export outcome counts per endpoint (`success=true|false`).

### Single-Writer Principle for Metric Streams

In multi-Collector gateway deployments, OTLP metric streams must preserve the single-writer principle (one writer per unique metric identity) to prevent out-of-order timestamp conflicts across replicas.

## 4. Implementation Checklist for Spec-Gen Tooling

- Validate that `resolver` defines exactly one of `static`, `dns`, `k8s`, or `aws_cloud_map` and that `protocol.otlp.endpoint` is omitted.
- Pair `routing_key: traceID` with headless-service DNS or `k8s` resolution whenever downstream pipelines run tail sampling.
- Alert on unexpected `otelcol_loadbalancer_num_backend_updates` spikes and `otelcol_loadbalancer_backend_outcome{success="false"}` ratios.
