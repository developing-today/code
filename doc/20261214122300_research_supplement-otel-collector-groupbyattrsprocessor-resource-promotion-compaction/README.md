# Research Supplement: OpenTelemetry Collector `groupbyattrsprocessor` -- Resource Promotion & Compaction

- **Batch**: `21513-b157` (`code-producer-seat`)
- **Track / Cells**: Track G (`G205`-`G207`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the OpenTelemetry Collector Contrib [`groupbyattrsprocessor` configuration](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/groupbyattrsprocessor/config.go) and maintainer guidance ([Issue #24022](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/24022), [Issue #27901](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/27901)), covering attribute promotion from spans/logs/metrics to Resource attributes, empty-`keys` compaction, pipeline placement with `batchprocessor`, and cardinality constraints.

## 2. Promoting Record Attributes to Resource Attributes (`G205`)

Standard `resourceprocessor` and `attributesprocessor` operate only within their own scope (Resource vs record attributes). `groupbyattrsprocessor` bridges that boundary:

- **`keys` configuration (`GroupByKeys []string`)**: Lists attribute keys to extract from individual spans, log records, or metric data points and move up onto their parent `Resource` attribute map, re-grouping records that share identical resulting Resource attributes.
- **Canonical use case**: Standardizing telemetry from emitters (such as service meshes or log receivers) that place `k8s.namespace.name`, `k8s.pod.name`, or `service.name` on individual spans/logs rather than on the OTLP `Resource`.

## 3. Empty `keys` Compaction and `batchprocessor` Pairing (`G206`)

- **Compaction mode (`keys: []`)**: `Config.GroupByKeys` explicitly permits an empty slice -- in that mode, the processor merges duplicate `Resource` / `InstrumentationScope` containers that carry identical attributes, reducing OTLP payload fragmentation.
- **Pipeline ordering**: Maintainer docs recommend placing `groupbyattrsprocessor` directly alongside `batchprocessor` as a consecutive step so records accumulated in a batch are compacted together under matching `Resource` / `InstrumentationScope` blocks before export.

## 4. Non-SQL Semantics and Cardinality Boundaries (`G207`)

- **Re-grouping, not SQL aggregation**: `groupbyattrsprocessor` reorganizes telemetry hierarchy by matching Resource attributes; it does not aggregate or collapse unmentioned attributes or numeric values like SQL `GROUP BY`.
- **No cardinality protection**: Grouping on high-cardinality record attributes (such as `http.url`, `user.id`, or `trace_id`) fractures every batch into one `Resource` per record, increasing OTLP wire overhead and downstream TSDB/backend cardinality rather than compacting it.

## 5. Actionable Engineering & Lint Takeaways

1. **Use `groupbyattrsprocessor` only for low-cardinality entity/resource keys (`service.name`, `k8s.namespace.name`, `k8s.pod.name`)**: Never include request-scoped or unbounded IDs in `keys`.
2. **Place `groupbyattrsprocessor` adjacent to `batchprocessor` in pipelines**: Maximize compaction of identical `Resource` containers prior to serialization.
3. **Use `keys: []` when downstream receivers fragment `ResourceSpans`/`ResourceLogs`**: Recompact redundant Resource envelopes without mutating record attributes.

## 6. References

- [OpenTelemetry Collector Contrib: `groupbyattrsprocessor/config.go`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/groupbyattrsprocessor/config.go)
- [OpenTelemetry Collector Contrib Issue #24022 (Promoting Span Attributes to Resource Attributes)](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/24022)
- [OpenTelemetry Collector Contrib Issue #27901 (`groupbyattrsprocessor` + `batchprocessor` Pairing)](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/27901)
