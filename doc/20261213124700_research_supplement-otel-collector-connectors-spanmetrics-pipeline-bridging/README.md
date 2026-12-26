# Research Supplement: OpenTelemetry Collector Connectors -- Pipeline Bridging & `spanmetrics`

- **Batch**: `21513-b110` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G142`-`G144`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes how OpenTelemetry Collector **connectors** bridge typed telemetry pipelines and derive metrics from traces, grounded in [Build a Connector -- OpenTelemetry Documentation](https://opentelemetry.io/docs/collector/extend/custom-component/connector/) and the [Span Metrics Connector README (OpenTelemetry Collector Contrib)](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/spanmetricsconnector/README.md).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Dual Exporter/Receiver Pipeline Role

Because every OpenTelemetry Collector pipeline handles a single telemetry signal type (traces, metrics, or logs), a **connector** acts simultaneously as:

- An **exporter** at the tail of one or more upstream pipelines, and
- A **receiver** at the head of one or more downstream pipelines.

This model supports three core topologies:

1. **Sequential / Merging Pipelining**: Merging multiple upstream pipelines (for example, `traces/regiona` and `traces/regionb`) into a shared downstream pipeline via a `forward` connector.
2. **Conditional Routing & Replication**: Fanning out or conditionally routing telemetry streams to prioritized or fallback pipelines.
3. **Cross-Signal Data Generation**: Consuming one signal type and emitting a derived signal type into the appropriate downstream pipeline.

### 2.2 `spanmetrics` Connector (Traces-to-Metrics Derivation)

- The `spanmetrics` connector ingests spans as an exporter on a `traces` pipeline and emits aggregated **Request, Error, and Duration (R.E.D.)** metrics as a receiver on a `metrics` pipeline (superseding the older processor-based pattern).
- Operators configure explicit histogram buckets (e.g., `100us`, `1ms`, `10ms`, `100ms`), optional extra span `dimensions` with defaults, and flush intervals.
- **Prometheus Interoperability Requirement**: When exporting derived span metrics through Prometheus components (such as generating `target_info`), incoming span resource attributes should carry `service.name` and `service.instance.id`.

## 3. Architecture & Operational Guardrails

| Hazard                                                            | Root Cause                                                                              | Guardrail                                                                                                                       |
| ----------------------------------------------------------------- | --------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| High-cardinality metric explosion from `spanmetrics`              | Adding unbounded span attributes (such as `user.id` or raw URL paths) into `dimensions` | Restrict `spanmetrics` dimensions to bounded low-cardinality keys (e.g., `http.route`, `url.scheme`, status code)               |
| Missing `target_info` or broken service correlation in Prometheus | Incoming spans omit `service.name` or `service.instance.id` resource attributes         | Enforce `service.name` and `service.instance.id` at SDK instrumentation or via a `resource` processor upstream of `spanmetrics` |
| Unintended pipeline cycles or fan-out amplification               | Wiring a connector as both exporter and receiver of the same pipeline                   | Keep connector DAGs strictly acyclic and place `memory_limiter` ahead of fan-out connectors                                     |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Build a Connector -- OpenTelemetry Documentation](https://opentelemetry.io/docs/collector/extend/custom-component/connector/)
- [Span Metrics Connector -- OpenTelemetry Collector Contrib](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/spanmetricsconnector/README.md)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | High-cardinality metric explosion from `spanmetrics` | Adding unbounded span attributes (such as `user.id` or raw URL paths) into `dimensions` | Restrict `spanmetrics` dimensions to bounded low-cardinality keys (e.g., `http.route`, `url.scheme`, status code) |
  | Missing `target_info` or broken service correlation in Prometheus | Incoming spans omit `service.name` or `service.instance.id` resource attributes | Enforce `service.name` and `service.instance.id` at SDK instrumentation or via a `resource` processor upstream of `spanmetrics` |
  | Unintended pipeline cycles or fan-out amplification | Wiring a connector as both exporter and receiver of the same pipeline | Keep connector DAGs strictly acyclic and place `memory_limiter` ahead of fan-out connectors |
