# Research Supplement: OpenTelemetry Collector `groupbyattrsprocessor` -- Resource Promotion & Compaction

- **Batch**: `21513-b186` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G244`-`G246`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the [Go Package Documentation for `groupbyattrsprocessor`](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/processor/groupbyattrsprocessor), the [OpenTelemetry Collector Contrib `CHANGELOG.md`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md), and [Contrib Weekly Report #45236](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/45236), covering attribute-to-Resource promotion and payload compaction.

## 2. Attribute Promotion & Resource Re-Association (`G244`)

- **Extracting Resources from flat formats**: `groupbyattrsprocessor` inspects spans, log records, and metric datapoints for attribute names listed in `keys`, moves those matching attributes onto a matching `Resource` (creating a new `Resource` if none matches), and removes the promoted grouping attributes from the individual metric datapoints.
- **Typical ingestion targets**: Particularly useful for flat telemetry sources (such as Fluent Bit logs or Prometheus metrics) where host, pod, or service identity arrives as per-record attributes/labels rather than OTLP `Resource` attributes.
- **Unmatched records**: If a span, log record, or datapoint contains none of the configured `keys`, it stays attached to its original `Resource` while duplicate instances of that `Resource` are still merged.

## 3. Compaction Mode & Pipeline Ordering (`G245`)

- **Empty `keys` for pure compaction**: Leaving `keys` empty (`keys: []`) is explicitly supported; in that mode, `groupbyattrsprocessor` compacts fragmented payloads by merging duplicate `Resource` and `InstrumentationLibrary` / `InstrumentationScope` blocks (common after `groupbytraceprocessor` or multi-request fan-in).
- **Consecutive placement with `batchprocessor`**: The official documentation recommends pairing `groupbyattrsprocessor` consecutively with `batchprocessor` so records accumulated across multiple incoming requests are compacted under shared Resources before serialization and export, reducing memory footprint, wire size, and export RPC count.

## 4. Downstream Sensitivity & Matcher Extensions (`G246`)

- **Re-compacting for sensitive consumers**: As noted in the Contrib changelog, placing `groupbyattrsprocessor` ahead of exporters or downstream consumers sensitive to fragmented `ResourceMetrics`/`ResourceSpans` guarantees deduplicated Resource blocks. Ongoing contrib work (`#45236`) also tracks prefix/regexp key matching for dynamic attribute promotion.

## 5. Actionable Engineering Takeaways

1. **Place `batch` before `groupbyattrs` (or pair them consecutively) on fan-in gateways**: Merges fragmented single-span/single-log Resources from concurrent clients into compact OTLP export batches.
2. **Use `keys: []` when you only want Resource/Scope deduplication**: Reclaims serialization overhead without altering attribute placement.
3. **Verify downstream PromQL/attribute queries after promoting metric keys**: Because promoted grouping keys are removed from individual datapoints and moved to the Resource, backends that do not auto-flatten Resource attributes need explicit mapping.

## 6. References

- [Go Package Reference: `opentelemetry-collector-contrib/processor/groupbyattrsprocessor`](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/processor/groupbyattrsprocessor)
- [OpenTelemetry Collector Contrib `CHANGELOG.md`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md)
- [GitHub Issue #45236: Contrib Weekly Report (`groupbyattrsprocessor` key matchers)](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/45236)
