# Research Supplement: OpenTelemetry Collector `roundrobinconnector` -- Pipeline Fan-Out & Scaling

- **Batch**: `21513-b177` (`code-producer-seat`)
- **Track / Cells**: Track G (`G232`-`G234`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the OpenTelemetry Collector Contrib documentation and release history for `roundrobinconnector` ([OpenTelemetry FYI: Roundrobin Connector](https://otel.fyi/components/connector/roundrobinconnector), [`opentelemetry-collector-contrib` v0.100.0 Release Notes](https://newreleases.io/project/github/open-telemetry/opentelemetry-collector-contrib/release/v0.100.0), and [`versions.yaml`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/versions.yaml)), explaining how the connector splits load evenly across parallel pipelines to scale single-threaded Collector components.

## 2. Purpose & Scaling Single-Threaded Components (`G232`)

- **Why `roundrobinconnector` exists**: Introduced in `opentelemetry-collector-contrib` v0.100.0 (PR #32853), `roundrobinconnector` forks a pipeline into multiple downstream pipelines of the **same signal type** and distributes incoming batches across them in round-robin order.
- **Scaling bottlenecked stages**: When a downstream processor or exporter is single-threaded or contends on an internal lock (for example, multiple `prometheus_remote_write/1`, `prometheus_remote_write/2` exporter instances), placing `round_robin` upstream partitions load evenly across parallel pipeline instances inside a single Collector process.

## 3. Configuration & Component Type Rename (`G233`)

- **Zero configuration settings**: `roundrobinconnector` requires no configuration fields -- declaring it under `connectors:` and wiring it as an exporter on the ingress pipeline and as a receiver on `N` egress pipelines activates round-robin distribution immediately.
- **Important rename (`roundrobin` -> `round_robin`)**: The component type was renamed from `roundrobin` to `round_robin` to follow OpenTelemetry's `snake_case` naming convention. While `roundrobin` remained temporarily accepted as a deprecated alias, new and migrated Collector configurations should use `round_robin:`.

## 4. Behavioral Boundaries & When Not to Use It (`G234`)

- **Load splitting, not broadcast**: Unlike listing multiple exporters directly in a pipeline (which broadcasts a copy of every batch to _every_ exporter), `round_robin` sends each batch to **only one** downstream pipeline in rotation.
- **Do not use ahead of stateful cross-batch aggregators**: Because round-robin splits batches across independent pipelines without key-based affinity, placing stateful processors that require all spans of a trace or all points of a metric series together (such as `tailsamplingprocessor` or `deltatocumulativeprocessor`) downstream of `round_robin` will break grouping; use key-aware routing (`loadbalancingexporter` / `routingconnector`) for stateful stages instead.

## 5. Actionable Engineering Takeaways

1. **Use `round_robin:` (not deprecated `roundrobin:`) in `connectors:`**: Prevents breaking upgrades when the legacy alias is removed.
2. **Fork stateless or lock-contended exporter pipelines with `round_robin`**: Multiplies throughput across named exporter instances (`exporter/1`, `exporter/2`, ...) without running extra Collector replicas.
3. **Never place trace- or series-stateful processors downstream of `round_robin`**: Round-robin distributes batches blindly without trace-ID or metric-series affinity.

## 6. References

- [OpenTelemetry FYI: Roundrobin Connector (`round_robin`)](https://otel.fyi/components/connector/roundrobinconnector)
- [GitHub Release: `opentelemetry-collector-contrib` v0.100.0 (`roundrobinconnector` #32853)](https://newreleases.io/project/github/open-telemetry/opentelemetry-collector-contrib/release/v0.100.0)
- [GitHub: `opentelemetry-collector-contrib` `versions.yaml`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/versions.yaml)
- **Load splitting, not broadcast**: Unlike listing multiple exporters directly in a pipeline (which broadcasts a copy of every batch to _every_ exporter), `round_robin` sends each batch to **only one** downstream pipeline in rotation.
