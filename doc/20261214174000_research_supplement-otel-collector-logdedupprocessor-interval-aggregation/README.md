# Research Supplement: OpenTelemetry Collector `logdedupprocessor` (`log_dedup`)

- **Batch**: `21513-b168` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G220`-`G222`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Log DeDuplication Processor (`logdedupprocessor`) - `opentelemetry-collector-contrib`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/logdedupprocessor/README.md) (alpha: logs; processor type renamed from `logdedup` to `log_dedup`), covering window-based identical-log collapsing, OTTL eligibility `conditions`, timestamp resolution modes, and cardinality bounding.

## 2. Identity Matching, `interval`, and `conditions` (`G220`)

- **Windowed deduplication**: Over each configured `interval` (default `10s`, after which counters reset), `log_dedup` collapses identical log records -- defined as matching in **body, resource attributes, severity, and log attributes** -- into a single emitted log carrying a `log_count` attribute (customizable via `log_count_attribute`).
- **Selective eligibility via OTTL `conditions`**: When `conditions` is empty, all logs are eligible for aggregation. When OTTL expressions are configured, logs matching at least one condition are aggregated while non-matching logs pass through untouched. (Note: un-prefixed paths like `attributes["foo"]` are deprecated and rewritten at startup; prefer prefixed OTTL attribute paths.)

## 3. Timestamp Resolution: `aggregated` vs `preserved` (`G221`)

- **Observed timestamps (always present)**: Every emitted aggregated log includes `first_observed_timestamp` and `last_observed_timestamp` recording arrival order at the processor (formatted in the configured IANA timezone, default `UTC`).
- **`timestamp_mode` controls `Timestamp` and event bounds**:
  - `aggregated` (default): Sets the emitted log's `Timestamp` to the emission time and attaches both `first_event_timestamp` and `last_event_timestamp` (when source logs carry a `Timestamp`).
  - `preserved`: Sets `Timestamp` to the first received log's original `Timestamp` (omitting `first_event_timestamp` since it is identical to `Timestamp`, while still emitting `last_event_timestamp`).
- **Arrival-order semantics**: "First" and "last" strictly reflect arrival order at the processor, not chronological event order.

## 4. Cardinality Protection (`metadata_cardinality_limit`) (`G222`)

- **Bounding memory usage**: Setting `metadata_cardinality_limit` (`uint32`, default `0` unlimited) caps the maximum number of distinct metadata combinations tracked simultaneously inside an aggregation window. Once reached, new combinations are rejected with a permanent error rather than growing Collector memory unboundedly.

## 5. Actionable Engineering Takeaways

1. **Migrate configs to the `log_dedup` processor type name**: Avoid startup deprecation warnings from the legacy `logdedup` identifier.
2. **Use `include_fields` / `exclude_fields` to strip volatile fields before matching**: High-entropy fields like request IDs prevent identical log lines from collapsing unless excluded.
3. **Set `metadata_cardinality_limit` in multi-tenant pipelines**: Protects Collector pods from OOM when noisy services emit unbounded distinct attribute sets.

## 6. References

- [Log DeDuplication Processor (`logdedupprocessor`) README - `opentelemetry-collector-contrib`](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/processor/logdedupprocessor/README.md)
