# Research Supplement: OpenTelemetry Collector `round_robin` (`roundrobinconnector`)

- **Batch**: `21513-b281` (`Track G`, cells `G370`-`G372`)
- **Primary Source**: OpenTelemetry Collector Contrib -- `roundrobinconnector` (`https://otel.fyi/components/connector/roundrobinconnector`; introduced in `v0.100.0`, `https://newreleases.io/project/github/open-telemetry/opentelemetry-collector-contrib/release/v0.100.0`)
- **Scope**: Additive, docs-only OpenTelemetry Collector pipeline reference covering `round_robin` load splitting across same-signal pipelines, naming migration from `roundrobin`, and scaling single-threaded downstream components.

## 1. Purpose and Component Naming Migration

The `round_robin` connector (`connector/roundrobinconnector`, included in the `contrib` and `k8s` Collector distributions) forks an incoming telemetry pipeline into multiple downstream pipelines of the **same signal type** and distributes incoming batches evenly in round-robin order rather than duplicating every batch to every consumer.

- **Naming transition**: The component type was renamed from `roundrobin` to `round_robin` to align with the OpenTelemetry `snake_case` naming convention. The legacy `roundrobin` identifier remains temporarily deprecated and slated for removal in a future release.
- **Zero-config declaration**: The connector defines no component-specific configuration fields; its routing targets are determined entirely by the `service.pipelines` graph that references it as an exporter on the upstream pipeline and as a receiver on two or more downstream pipelines.

## 2. Scaling Pattern for Single-Threaded Exporters and Processors

Standard OpenTelemetry Collector fan-out duplicates every batch to every exporter listed in a pipeline. By contrast, inserting `round_robin` between an ingress pipeline and multiple parallel egress pipelines (for example, `prometheus_remote_write/1` and `prometheus_remote_write/2`) partitions batches 1-to-N across downstream instances:

```yaml
receivers:
  otlp:
exporters:
  prometheus_remote_write/1:
  prometheus_remote_write/2:
connectors:
  round_robin:
```

This pattern lets operators scale out single-threaded or lock-contended downstream processors and exporters horizontally within a single Collector process without duplicating telemetry volume.

## 3. Operational Caveats

- **Signal-type symmetry**: Upstream and downstream pipelines connected by `round_robin` must share the same signal type (traces-to-traces, metrics-to-metrics, or logs-to-logs).
- **No affinity or trace-ID stickiness**: Because `round_robin` rotates across downstream pipelines at batch granularity without inspecting trace IDs or resource attributes, stateful processors that require trace-wide grouping (such as tail sampling) must not be placed downstream of `round_robin` unless trace affinity is enforced upstream.

## 4. Verification Boundary

This supplement is docs-only (`compiled_by_producer: false`). It summarizes upstream OpenTelemetry Collector `round_robin` connector behavior for observability pipeline design without modifying repository code or claiming compiled verification.
