# OpenTelemetry Collector Log DeDuplication Processor (`logdedupprocessor`): Windowed Aggregation, OTTL Conditions, and Field Filtering

- **Track / Matrix Cells**: Track G (`G349`-`G351`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b265` (`offset-producer-seat`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `logdedupprocessor` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/logdedupprocessor/README.md
  - OneUptime Engineering Guide, "Deduplicate Redundant Log Lines Using the OpenTelemetry Log Dedup Processor" (2026): https://oneuptime.com/blog/post/2026-02-06-deduplicate-log-lines-opentelemetry-dedup-processor/view

## 1. Purpose and Deduplication Window Semantics

Retry loops, health-check probes, and failing downstream connections frequently emit hundreds of identical log records per minute, inflating log ingestion and storage costs without adding diagnostic signal. The OpenTelemetry Collector Contrib `logdedupprocessor` buffers identical log records over a configurable `interval` (default `10s`) and emits a single representative log record annotated with the deduplicated count and observation bounds.

By default, two log records are considered identical when their **body**, **resource attributes**, **severity**, and **log attributes** all match exactly. After each `interval`, the processor flushes the representative record (the first observed record in the window) with these added attributes:

- `log_count` (configurable via `log_count_attribute`): Total number of matching logs collapsed in the window.
- `first_observed_timestamp` and `last_observed_timestamp`: First and last observation times in the window (formatted in `timezone`, default `UTC`).
- `first_event_timestamp` and `last_event_timestamp`: Event timestamps from the first and last log records in the window (`first_event_timestamp` is added when `timestamp_mode` is `aggregated`).

## 2. Core Configuration Controls

| Parameter             | Default      | Semantics and Operational Impact                                                                                                                                                                                                                                         |
| --------------------- | ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| `interval`            | `10s`        | Aggregation window duration; counters reset after each flush. Longer intervals increase compression at the expense of delivery latency and Collector RAM.                                                                                                                |
| `conditions`          | `[]`         | Slice of OTTL expressions (using context-prefixed paths like `log.attributes["foo"]`, `resource.attributes["bar"]`). If empty, all logs are eligible; if set, only logs matching at least one condition are deduplicated while non-matching logs pass through untouched. |
| `log_count_attribute` | `log_count`  | Attribute key storing the collapsed record count.                                                                                                                                                                                                                        |
| `include_fields`      | `[]`         | Dot-delimited list of body/attribute fields to include in equality matching (escape literal dots with `\`). Mutually exclusive with `exclude_fields`.                                                                                                                    |
| `exclude_fields`      | `[]`         | Dot-delimited list of body/attribute fields ignored during matching. **Important**: excluded fields are also stripped from the emitted aggregated record. Mutually exclusive with `include_fields`.                                                                      |
| `timestamp_mode`      | `aggregated` | `aggregated` sets emitted `Timestamp` to flush time (adding `first_event_timestamp`); `preserved` keeps the `Timestamp` of the first log received in the window.                                                                                                         |
| `timezone`            | `UTC`        | IANA timezone string (e.g., `America/New_York`) for emitted timestamp attributes.                                                                                                                                                                                        |

## 3. Pipeline Composition and Pitfalls

1. **Normalize Variable Substrings Upstream**: Raw messages like `"Query completed, took 142ms"` vs. `"Query completed, took 287ms"` will not match as duplicates. Run `transformprocessor` (`replace_pattern`) ahead of `logdedupprocessor` to normalize volatile durations, request IDs, or ephemeral ports when collapsing high-volume noise.
2. **Never Deduplicate Audit or Security Streams**: Security, billing, and compliance logs require individual event fidelity. Use `conditions` (or route via `routingconnector` into a separate pipeline) to exempt audit streams from deduplication.
3. **Stateful Memory Bounding**: Because `logdedupprocessor` retains unique log keys in memory for the duration of `interval`, always place `memory_limiter` ahead of it and avoid large `interval` values on high-cardinality unstructured log streams.
   | Parameter | Default | Semantics and Operational Impact |
   | --- | --- | --- |
   | `interval` | `10s` | Aggregation window duration; counters reset after each flush. Longer intervals increase compression at the expense of delivery latency and Collector RAM. |
   | `conditions` | `[]` | Slice of OTTL expressions (using context-prefixed paths like `log.attributes["foo"]`, `resource.attributes["bar"]`). If empty, all logs are eligible; if set, only logs matching at least one condition are deduplicated while non-matching logs pass through untouched. |
   | `log_count_attribute` | `log_count` | Attribute key storing the collapsed record count. |
   | `include_fields` | `[]` | Dot-delimited list of body/attribute fields to include in equality matching (escape literal dots with `\`). Mutually exclusive with `exclude_fields`. |
   | `exclude_fields` | `[]` | Dot-delimited list of body/attribute fields ignored during matching. **Important**: excluded fields are also stripped from the emitted aggregated record. Mutually exclusive with `include_fields`. |
   | `timestamp_mode` | `aggregated` | `aggregated` sets emitted `Timestamp` to flush time (adding `first_event_timestamp`); `preserved` keeps the `Timestamp` of the first log received in the window. |
   | `timezone` | `UTC` | IANA timezone string (e.g., `America/New_York`) for emitted timestamp attributes. |
