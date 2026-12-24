# Note — OpenTelemetry Collector `logdedupprocessor` time-windowed deduplication (#25760)

Refs #25760, #21513. Primary source: opentelemetry-collector-contrib
`processor/logdedupprocessor/README.md` (alpha, logs; type renamed
`logdedup` → `log_dedup`). Related in-tree supplement:
`doc/20261214174000_research_supplement-otel-collector-logdedupprocessor-interval-aggregation/`.

## How it works

Over each `interval` window (default `10s`, counters reset at window end),
identical log records — matching body, resource attributes, severity, and
log attributes — collapse into one emitted record carrying a count.

| Setting                                | Meaning                                                                                                                                           |
| -------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------- |
| `interval`                             | Aggregation window length; identical logs inside one window emit once                                                                             |
| `log_count_attribute`                  | Name of the count attribute on the emitted record (default `log_count`)                                                                           |
| `timestamp_mode: aggregated` (default) | Emitted `Timestamp` = emission time; attaches `first_event_timestamp` + `last_event_timestamp` when source logs carry timestamps                  |
| `timestamp_mode: preserved`            | Emitted `Timestamp` = first received log's original timestamp; `first_event_timestamp` omitted (identical), `last_event_timestamp` still attached |
| `metadata_cardinality_limit`           | Caps distinct metadata combinations tracked; protects the dedup cache from unbounded growth                                                       |
| `conditions`                           | OTTL expressions selecting which logs are eligible; empty = all logs                                                                              |

Every emitted record also carries `first_observed_timestamp` /
`last_observed_timestamp` (arrival order at the processor, not chronological
event order), in the configured timezone (default UTC).

## OTTL conditions example

Deduplicate only noisy health-check logs; everything else passes through
untouched:

```yaml
processors:
  log_dedup:
    interval: 30s
    log_count_attribute: log_count
    timestamp_mode: preserved
    metadata_cardinality_limit: 1000
    conditions:
      - attributes["http.route"] == "/healthz"
      - severity_number < SEVERITY_NUMBER_WARN
```

A log matching at least one condition is aggregated; non-matching logs are
forwarded immediately and unmodified. Prefer prefixed OTTL paths
(`attributes[...]`, `resource.attributes[...]`); un-prefixed paths are
deprecated and rewritten at startup.

## Caveats — when dedup is the wrong tool

- **Memory/cardinality:** the cache holds one entry per distinct
  (body, resource, severity, attributes) tuple per window. High-cardinality
  attributes (request IDs, timestamps in body) defeat matching _and_ bloat
  the cache; `metadata_cardinality_limit` bounds metadata, not body variety.
  Strip volatile attributes upstream (transform processor) or don't dedup.
- **Latency:** aggregated logs emit at window end — up to `interval` late.
  Wrong for alerting paths that need the first occurrence immediately.
- **Lossy by design:** only the count and first/last timestamps survive;
  per-occurrence attribute variation inside a window is discarded.
- **Alpha stability:** logs signal is alpha; config names have already been
  renamed once (`logdedup` → `log_dedup`). Pin the collector version.
- Prefer sampling/filtering when the goal is volume reduction of _distinct_
  logs; dedup only helps when the same record repeats verbatim.
