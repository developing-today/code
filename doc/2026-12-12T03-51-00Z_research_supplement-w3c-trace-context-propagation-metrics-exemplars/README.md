# Track G Supplement (G55-G57): W3C Trace Context Propagation & Metrics-to-Traces Exemplars in Rust

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Operations & Diagnostics) -- `G55`, `G56`, `G57`
- **Created**: 2026-12-12T03:51:00Z

## 1. Scope & Motivation

When a latency spike appears on an ID p99 histogram, operators need to jump directly
from the anomalous metric bucket to a concrete distributed trace spanning client,
gateway, sync relay, and storage. Combining **W3C Trace Context** HTTP propagation
with **OpenMetrics/Prometheus Exemplars** bridges metrics and traces without
high-cardinality metric labels.

## 2. W3C Trace Context Header Contract (`G55`)

| Header            | Purpose                                                                                                               | Mandatory Compliance Rules                                                                                                                                                                               |
| ----------------- | --------------------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`traceparent`** | Portable, fixed-length position of the request in the trace graph (`version`, `trace-id`, `parent-id`, `trace-flags`) | Must always be set when participating; on outgoing calls update `parent-id` to current operation and set `sampled` flag; if invalid/unparseable, generate a fresh `traceparent` and discard `tracestate` |
| **`tracestate`**  | Optional vendor-specific key/value list extending `traceparent`                                                       | Invalid without an accompanying `traceparent` (MUST be discarded if `traceparent` is absent); added/modified keys MUST move to the left (beginning) of the list; do not delete foreign vendor keys       |

Primary references:

- W3C Trace Context Recommendation (`traceparent` / `tracestate`): https://www.w3.org/TR/trace-context/
- `tracing_opentelemetry::OpenTelemetryLayer` docs: https://docs.rs/tracing-opentelemetry/latest/tracing_opentelemetry/struct.OpenTelemetryLayer.html
- `autometrics::exemplars` (Prometheus / OpenMetrics exemplar attachment from `tracing-opentelemetry`): https://docs.rs/autometrics/latest/autometrics/exemplars/index.html

## 3. Connecting Metrics to Traces with Exemplars in Rust (`G56`)

- **Span Context Attachment**: Adding `tracing_opentelemetry::OpenTelemetryLayer` to
  the `tracing` subscriber ensures an `opentelemetry::Context` (carrying `trace_id` and
  `span_id`) is attached to every active `tracing::Span`, while also supporting source
  location, thread attributes, busy/idle inactivity tracking, and error-to-exception
  mapping.
- **Exemplar Extraction & Scrape Requirements**: Libraries such as `autometrics`
  (backed by `prometheus-client`) extract `trace_id` and `span_id` from the current
  span's OpenTelemetry `Context` and attach them as exemplars to metric samples.
- **OpenMetrics Content-Type**: Prometheus requires `--enable-feature=exemplar-storage`
  and scrapes exemplars only when the `/metrics` endpoint responds with
  `Content-Type: application/openmetrics-text; version=1.0.0; charset=utf-8` (not the
  legacy Prometheus text format).

## 4. Observability Rollout Recommendations for ID (`G57`)

1. **Always Forward `traceparent` + `tracestate` at Every Hop**: Even lightweight
   proxies or background sync workers that do not sample locally MUST forward W3C Trace
   Context headers verbatim so end-to-end traces never fragment.
2. **Serve OpenMetrics 1.0.0 with Exemplars on Latency Histograms**: Attach `trace_id`
   and `span_id` exemplars to HTTP and sync-RPC latency histograms instead of adding
   request IDs as metric labels, keeping cardinality flat while enabling one-click
   drill-down into slow traces.
3. **Preserve Foreign `tracestate` Entries**: When updating ID-specific `tracestate`
   keys, prepend them cleanly without stripping upstream CDN or load-balancer entries.
   | Header | Purpose | Mandatory Compliance Rules |
   | --- | --- | --- |
   | **`tracestate`** | Optional vendor-specific key/value list extending `traceparent` | Invalid without an accompanying `traceparent` (MUST be discarded if `traceparent` is absent); added/modified keys MUST move to the left (beginning) of the list; do not delete foreign vendor keys |
