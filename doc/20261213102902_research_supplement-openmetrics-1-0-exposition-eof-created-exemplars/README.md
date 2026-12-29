# Research Supplement: OpenMetrics 1.0 Exposition Format, `# EOF`, `_created` & Exemplars

- **Batch**: `21513-b105` (`code-producer-seat`)
- **Track / Cells**: Track G (`G136`-`G138`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the strict wire-level exposition rules, data types, and exemplar constraints from the [OpenMetrics 1.0 Specification](https://prometheus.io/docs/specs/om/open_metrics_spec/).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Wire Framing & Media Type Requirements

OpenMetrics 1.0 tightens legacy Prometheus text exposition into a strict, unambiguous wire grammar:

- **Content-Type**: MUST be `application/openmetrics-text; version=1.0.0; charset=utf-8`.
- **Line Endings & Encoding**: Strings MUST be valid UTF-8 (ASCII `0x0` NULL is valid UTF-8 and MUST be supported). Line endings MUST use LF (`\n`) and MUST NOT contain CR (`\r`).
- **Mandatory `# EOF` Terminator**: Expositions MUST end with `# EOF` (and SHOULD end with `# EOF\n`), enabling scrapers to reliably detect truncated HTTP responses rather than silently ingesting partial scrapes.

### 2.2 Data Types, Timestamps & `_created` Semantics

- **Values & Booleans**: Values MUST be floating point or integer (ingestors MAY only support `float64`); `NaN`, `+Inf`, and `-Inf` MUST be supported (`NaN` MUST NOT be treated as a missing value). Booleans MUST encode as `1==true`, `0==false`.
- **Timestamps**: Unix Epoch in seconds (negative timestamps allowed). MetricPoints SHOULD NOT carry explicit timestamps; if multiple MetricPoints exist for a Metric, their timestamps MUST be monotonically increasing. When second-resolution truncation causes apparent duplicates, the MetricPoint with the earliest timestamp MUST be used.
- **Label Rules**: Label names beginning with underscores (`_`) are RESERVED and MUST NOT be used unless defined by the standard; label names MUST be unique within a `LabelSet`; empty label values SHOULD be treated as absent.
- **`_created` Counter Timestamps**: Counter families expose monotonic `_total` values and optional `_created` timestamps (allowing downstream rate calculations to distinguish a newly started zero-to-N counter from a counter reset); note that `_created` can appear slightly after a sample or exemplar timestamp due to clock/ordering nuances.

### 2.3 Exemplars (Trace-to-Metric Correlation)

- **Structure**: Exemplars attach an out-of-band reference (typically `trace_id` / `span_id`) consisting of a `LabelSet`, a value, and an optional timestamp (each independent of the parent MetricPoint's LabelSet and timestamp).
- **128-Code-Point Limit**: The combined length of all label names and values in an exemplar's `LabelSet` MUST NOT exceed **128 UTF-8 character code points** (excluding text formatting syntax characters such as `"`, `,`, `=`). Ingestors MAY discard exemplars.

## 3. Architecture & Operational Guardrails

| Hazard                                                   | Root Cause                                                                             | Guardrail                                                                                                                        |
| -------------------------------------------------------- | -------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| Scraper rejects OpenMetrics response or flags truncation | Omitting `# EOF\n` or emitting CRLF (`\r\n`) line endings                              | Always emit LF-only lines and terminate every OpenMetrics payload with `# EOF\n`                                                 |
| Exemplars silently dropped by collector                  | Exemplar `LabelSet` exceeds the 128 UTF-8 code-point combined name+value budget        | Restrict exemplar labels strictly to compact correlation keys (e.g., `trace_id`, `span_id`) and assert length <= 128 code points |
| Counter naming mismatch across agents                    | Exposing counter MetricFamily names with duplicate `_total` suffixes or untyped series | Declare `# TYPE <family> counter` on the base family name and emit `<family>_total` samples per OpenMetrics 1.0                  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [OpenMetrics 1.0 Specification -- Prometheus Documentation](https://prometheus.io/docs/specs/om/open_metrics_spec/)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Scraper rejects OpenMetrics response or flags truncation | Omitting `# EOF\n` or emitting CRLF (`\r\n`) line endings | Always emit LF-only lines and terminate every OpenMetrics payload with `# EOF\n` |
  | Exemplars silently dropped by collector | Exemplar `LabelSet` exceeds the 128 UTF-8 code-point combined name+value budget | Restrict exemplar labels strictly to compact correlation keys (e.g., `trace_id`, `span_id`) and assert length <= 128 code points |
  | Counter naming mismatch across agents | Exposing counter MetricFamily names with duplicate `_total` suffixes or untyped series | Declare `# TYPE <family> counter` on the base family name and emit `<family>_total` samples per OpenMetrics 1.0 |
