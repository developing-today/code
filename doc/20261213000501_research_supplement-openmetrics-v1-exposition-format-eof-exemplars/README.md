# Track G Supplement (G109-G111): OpenMetrics 1.0 Exposition Format -- Suffixes, # EOF & Exemplars

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry, Metrics & Logging) -- `G109`, `G110`, `G111`
- **Created**: 2026-12-13T00:05:00Z

## 1. Scope & Motivation

OpenMetrics 1.0 formalizes the Prometheus text exposition format into a strict,
interoperable wire specification (`application/openmetrics-text; version=1.0.0;
charset=utf-8`). Exporters that emit legacy Prometheus 0.0.4 text without
respecting OpenMetrics' stricter suffix, terminator, and exemplar rules fail
strict parsers or silently drop trace-linked exemplars.

## 2. Wire Framing, Line Endings & `# EOF` Terminator (`G109`)

- **Content-Type**: Expositions MUST be served with
  `application/openmetrics-text; version=1.0.0; charset=utf-8`.
- **Line Endings**: Line endings MUST use line feed (`\n`) only and MUST NOT
  contain carriage returns (`\r`).
- **Mandatory `# EOF`**: Every complete exposition MUST end with `# EOF` (and
  SHOULD end with `# EOF\n`), enabling scrapers to detect truncated HTTP
  responses rather than ingesting partial metric sets.
- **Timestamps**: `MetricPoint`s SHOULD NOT carry explicit timestamps unless
  necessary; when multiple points exist for one metric, timestamps MUST be
  monotonically increasing.

## 3. MetricFamily Metadata & Reserved Suffixes (`G110`)

Every `MetricFamily` carries unique `snake_case` naming plus `TYPE`, `HELP`,
and optional `UNIT` metadata. Colons (`:`) are reserved for recording-rule
aggregations, and leading underscores (`_`) are reserved by the specification.

| MetricFamily Type  | Reserved Sample Suffixes                   | Collision Constraint                                                                       |
| ------------------ | ------------------------------------------ | ------------------------------------------------------------------------------------------ |
| **Counter**        | `_total`, `_created`                       | Cannot coexist with a Gauge named `<name>_created` or `<name>_total` in the same MetricSet |
| **Summary**        | `_count`, `_sum`, `_created`, `""` (empty) | Quantile samples use the base name with a `quantile` label                                 |
| **Histogram**      | `_count`, `_sum`, `_bucket`, `_created`    | Bucket samples carry an `le` label                                                         |
| **GaugeHistogram** | `_gcount`, `_gsum`, `_bucket`              | Uses `_gcount`/`_gsum` to distinguish non-monotonic gauge histograms                       |

## 4. Exemplars & Cardinality Bounds (`G111`)

- **Structure**: Exemplars attach out-of-band references (most commonly
  `trace_id` / `span_id`) to Counter or Histogram bucket samples. Each exemplar
  MUST contain a `LabelSet` and a numeric value, and MAY include a timestamp.
- **128-Code-Point Budget**: The combined length of all label names and label
  values in an Exemplar's `LabelSet` MUST NOT exceed **128 UTF-8 character code
  points** (excluding text-format punctuation such as `"`, `,`, `=`).
- **Best-Effort Ingestion**: Per the specification, ingestors MAY discard
  exemplars, so application logic must treat exemplars as diagnostic telemetry
  hints rather than guaranteed audit logs.

## 5. Primary References

- OpenMetrics 1.0 Specification (Markdown):
  https://github.com/prometheus/OpenMetrics/blob/master/specification/OpenMetrics.md
- OpenMetrics Internet-Draft Specification (Text):
  https://github.com/prometheus/OpenMetrics/blob/main/specification/OpenMetrics.txt
