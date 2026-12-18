# OpenTelemetry Collector `metricstransformprocessor`: Within-Batch Metric Renaming, Scaling, and Aggregation

- **Track / Cells**: Track G (`G355`-`G357`)
- **Batch**: `21513-b269`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

The OpenTelemetry Collector Contrib **`metricstransformprocessor`** (Beta stability, metrics signal only) applies structural transformations to OpenTelemetry metrics inside a Collector pipeline. Whereas `attributesprocessor` only performs simple key-value edits on data point attributes, `metricstransformprocessor` supports metric-level structural operations including renaming metrics, toggling numeric data types, scaling numeric values, deleting matching data points, and aggregating across labels or label values.

## Supported Metric Transformation Operations

Per the upstream `metricstransformprocessor` specification, supported operations include:

1. **Rename Metrics**: Change a metric name (for example, renaming `system.cpu.usage` to `system.cpu.usage_time`).
2. **Add Labels**: Attach a new label key-value pair (such as `identifier: "1"`) to all data points of a matched metric.
3. **Rename Label Keys**: Rename an existing attribute key across data points (for example, `state` to `cpu_state`).
4. **Rename Label Values**: Map specific label values under a key to normalized values (for example, remapping `state="idle"` to `state="-"`).
5. **Delete Data Points**: Drop individual data points matching a label value predicate (for example, removing all points where `state="idle"`).
6. **Toggle Data Type**: Convert data point values between `int` and `double` representations.
7. **Scale Value**: Multiply data point values by a constant factor (for example, multiplying by `1000` to convert seconds to milliseconds).
8. **Aggregate Across Labels / Label Values**: Collapse high-cardinality dimensions or combine selected label values into a single aggregated series.

## Critical Scope Boundary: Within-Batch Only

`metricstransformprocessor` operates **strictly within a single incoming batch of metrics**:

- It maintains **no cross-batch state** and does not wait for or combine metrics arriving in separate batches.
- Consequently, it is **not suitable for fleet-wide aggregation** across multiple independent hosts, pods, or clients whose metrics arrive in separate OTLP requests or collector batches.
- For cross-batch or time-windowed metric aggregation, use stateful components or downstream metric backends, and ensure any upstream `batchprocessor` placement matches the intended per-batch grouping boundaries.

## Positioning Relative to `attributesprocessor` and `transformprocessor`

- Use `metricstransformprocessor` when pipelines require dedicated metric-structural primitives (such as `toggle_scalar_data_type`, `scale_value`, or within-batch label aggregation) that `attributesprocessor` cannot perform.
- For general-purpose cross-signal OTTL transformations, evaluate `transformprocessor` alongside `metricstransformprocessor` to avoid duplicating simple attribute edits across multiple processors.

## Primary Sources

- [OpenTelemetry Collector Contrib: metricstransformprocessor README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/metricstransformprocessor/README.md)
- [OpenTelemetry Collector Contrib: attributesprocessor README (Metric Transform Comparison)](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/attributesprocessor/README.md)
