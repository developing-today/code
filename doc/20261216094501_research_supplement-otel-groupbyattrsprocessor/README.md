# OpenTelemetry Collector `groupbyattrsprocessor`: Resource Promotion and Compaction

- **Batch**: `21513-b245` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G322`-`G324`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Purpose and Core Mechanics

The OpenTelemetry Collector Contrib `groupbyattrsprocessor` re-associates spans, log records, and metric data points with new or existing `Resource` objects based on a configured list of attribute keys (`keys`), and compacts fragmented telemetry records under matching `Resource` and `InstrumentationScope` containers.

Typical use cases:

- **Extracting Resources from flat formats**: Promoting host, pod, or workload attributes arriving from flat pipelines (such as Fluentbit logs or Prometheus metric labels) into structured OpenTelemetry `Resource` attributes.
- **Compacting fragmented batches**: Merging duplicate `Resource` and `InstrumentationScope` instances (for example, after `groupbytraceprocessor` or multi-request ingestion) to reduce memory footprint, serialization overhead, and export request count.

## 2. Configuration and Attribute Mutation Semantics

```yaml
processors:
  groupbyattrs:
    keys:
      - host.name
      - service.instance.id
```

1. **Key promotion and removal**: For each span, log record, or metric data point containing any configured key in `keys`, `groupbyattrsprocessor` copies those key-value pairs onto the target `Resource` (creating one if no matching `Resource` exists) and **deletes those promoted keys from the record's own attributes**.
2. **Absent-key preservation**: If none of the specified keys are present on a record, it remains attached to its existing `Resource`, while duplicate instances of identical `Resource`s are still compacted.
3. **Compaction-only mode**: An empty `keys: []` slice is explicitly permitted in `Config` (`GroupByKeys []string`) to run pure Resource/InstrumentationScope compaction without promoting any attributes.

## 3. Pipeline Placement and Cardinality Guardrails

- **Pair with `batchprocessor`**: Run `groupbyattrs` immediately before or alongside `batchprocessor` so compacted `Resource` groups flow into fewer, denser outbound export batches.
- **Avoid high-cardinality promotion**: Promoting unbounded per-request or high-cardinality keys (such as raw tenant or user IDs) into `Resource` attributes can explode indexed stream labels in log/metric backends; keep `Resource` scoped to process/entity identity or isolate tenant promotion to dedicated non-metric exporter branches.

## 4. Sources

- OpenTelemetry Collector Contrib (`groupbyattrsprocessor/config.go`): https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/groupbyattrsprocessor/config.go
- Groupbyattrs Processor Reference: https://otel.fyi/components/processor/groupbyattrsprocessor
- Multi-Tenant Resource Attribute Cardinality Guide: https://oneuptime.com/blog/post/2026-12-06-keep-request-tenant-ids-out-of-opentelemetry-resources/view
