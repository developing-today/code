# Research Supplement: OpenTelemetry Collector `countconnector` -- OTTL-Driven Signal Counting

- **Batch**: `21513-b166` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G217`-`G219`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Count Connector (`countconnector`) - `opentelemetry-collector-contrib`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/countconnector/README.md), examining how the connector bridges traces, metrics, and logs pipelines into metric pipelines by counting telemetry records with optional OpenTelemetry Transformation Language (OTTL) conditions and attribute dimensions.

## 2. Pipeline Bridging & Default Metrics (`G217`)

- **Zero-config default behavior**: Wired as an exporter in an input pipeline (`traces`, `metrics`, or `logs`) and as a receiver in a downstream `metrics` pipeline, `countconnector` emits built-in count metrics when no custom metrics are declared for a signal type:
  - `traces` -> `trace.span.count` and `trace.span.event.count`
  - `metrics` -> `metric.count` and `metric.datapoint.count`
  - `logs` -> `log.record.count`
- **Custom override suppresses defaults**: Defining any custom metric under `spans`, `spanevents`, `metrics`, `datapoints`, or `logs` disables the default count metric for that specific data type, preventing unintended double-emission.

## 3. OTTL `conditions` Semantics (`G218`)

- **Disjunctive (OR) matching**: Each custom metric accepts an optional `conditions` list of OTTL boolean expressions (for example, `spanevent.attributes["env"] == "prod"` or `spanevent.name == "prodevent"`). A telemetry record is counted if it matches _any_ condition in the list (conditions are ORed together).
- **Scoped per data type**: Custom counters can be declared independently for `spans`, `spanevents`, `metrics`, `datapoints`, and `logs` within a single `count` connector instance.

## 4. Metric `attributes` & `default_value` Fallbacks (`G219`)

- **Controlled dimensionality**: Custom metrics can extract specific attribute keys via `attributes` entries (`key` plus optional `default_value` of type string, integer, or float).
- **Missing-attribute handling**: Supplying `default_value` (such as `unspecified_environment` for an `env` key) keeps time-series labels explicit when incoming records omit the attribute, simplifying downstream alert and dashboard queries.

## 5. Actionable Engineering Takeaways

1. **Declare explicit custom metrics when filtering**: Remember that adding a single custom metric under `logs` suppresses `log.record.count`; add an explicit catch-all counter if you still need total volume alongside filtered counts.
2. **Keep `attributes` low-cardinality**: Extract bounded operational labels (`env`, `service.name`, `severity`) rather than unbounded identifiers (such as request IDs) to protect downstream metric backends.
3. **Use `countconnector` for lightweight telemetry volume SLIs**: Measure dropped/matched log or span-event volumes inside the Collector without shipping full raw payloads to a metrics store.

## 6. References

- [Count Connector (`countconnector`) README - `opentelemetry-collector-contrib`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/connector/countconnector/README.md)
- **Disjunctive (OR) matching**: Each custom metric accepts an optional `conditions` list of OTTL boolean expressions (for example, `spanevent.attributes["env"] == "prod"` or `spanevent.name == "prodevent"`). A telemetry record is counted if it matches *any* condition in the list (conditions are ORed together).
