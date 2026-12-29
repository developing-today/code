# Track G Supplement (G49-G51): Prometheus Native Histograms, OpenTelemetry Metrics & Cardinality Bounds in Rust

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Operations & Diagnostics) -- `G49`, `G50`, `G51`
- **Created**: 2026-12-12T01:41:00Z

## 1. Scope & Motivation

Metrics complement structured `tracing` spans (covered in `G46`-`G48`) by providing
low-overhead, aggregatable counters, gauges, and latency distributions for ID's HTTP
API, WebSocket/CRDT sync loop, and blob store. Poorly chosen histogram buckets hide
tail latency spikes, while unbounded label values (such as document IDs or peer IDs)
cause time-series cardinality explosions that destabilize monitoring backends.

## 2. Explicit vs. Native / Exponential Histograms (`G49`)

| Dimension               | Classic Explicit-Bucket Histogram                              | Prometheus Native / OTel Exponential Histogram                                          |
| ----------------------- | -------------------------------------------------------------- | --------------------------------------------------------------------------------------- |
| Bucket boundaries       | Manually configured upfront (`[0.005, 0.01, ..., 10.0]`)       | Automatically scaled logarithmic buckets (`base = 2**(2**(-scale))`)                    |
| Tail-latency accuracy   | Blind outside configured range; coarse between wide boundaries | Preserves relative precision across orders of magnitude without manual tuning           |
| Downscaling / merging   | Incompatible if two services choose different bucket arrays    | Perfect subsetting: higher-scale buckets fold cleanly into lower scales                 |
| Wire & storage cost     | One time series per bucket (`le` label)                        | Single sparse native histogram sample (protobuf / OTLP)                                 |
| Ecosystem compatibility | Universal (Prometheus text & OpenMetrics)                      | Supported in Prometheus native protobuf & OTLP; scale valid in `[-4, 8]` for Prometheus |

Primary references:

- Prometheus Native Histograms specification: https://prometheus.io/docs/specs/native_histograms/
- OpenTelemetry Metrics Data Model (ExponentialHistogram): https://opentelemetry.io/docs/specs/otel/metrics/data-model/
- OpenTelemetry Prometheus & OpenMetrics Compatibility: https://opentelemetry.io/docs/specs/otel/compatibility/prometheus_and_openmetrics/
- Prometheus Metric and Label Naming Best Practices: https://prometheus.io/docs/practices/naming/
- Prometheus Data Model: https://prometheus.io/docs/concepts/data_model/
- `opentelemetry-prometheus` crate: https://crates.io/crates/opentelemetry-prometheus

## 3. Naming Conventions & Unit Hygiene (`G50`)

Following Prometheus and OpenTelemetry conventions keeps dashboards and alerts portable:

1. **Application Prefix**: Prefix ID-owned metrics with a single domain namespace
   (e.g., `id_http_request_duration_seconds`, `id_blob_store_reads_total`).
2. **Base Units & Plural Suffixes**: Always emit SI base units (`seconds`, `bytes`),
   never milliseconds or megabytes, and append `_total` to monotonic counters.
3. **OTLP vs. Scrape Export**: For new OpenTelemetry-instrumented Rust services,
   `opentelemetry-otlp` is recommended over text-only Prometheus scraping because
   modern Prometheus supports native OTLP ingestion and preserves exponential
   histograms cleanly (with `scale` clamped to `[-4, 8]`).

## 4. Label Cardinality Guardrails (`G51`)

Every unique combination of `(metric_name, label_key=label_value)` creates a distinct
time series in TSDB memory. ID instrumentation should enforce hard cardinality rules:

- **Forbidden Label Values**: Never attach unbounded identifiers -- document IDs,
  BLAKE3 blob hashes, peer public keys, full URL paths with parameters, or client IP
  addresses -- as metric labels. Attach those to `tracing` spans or exemplars instead.
- **Bounded Enumerations Only**: Restrict labels to low-cardinality enums such as
  HTTP route templates (`/api/docs/:id`), HTTP method, status class (`2xx`/`4xx`/`5xx`),
  sync message type, or storage error kind.
- **Cardinality Budget**: Keep total active series per ID node under a predictable
  ceiling (e.g., < 5,000 series) and review new label additions in PRs just like
  schema changes.
  | Dimension | Classic Explicit-Bucket Histogram | Prometheus Native / OTel Exponential Histogram |
  | --- | --- | --- |
  | Bucket boundaries | Manually configured upfront (`[0.005, 0.01, ..., 10.0]`) | Automatically scaled logarithmic buckets (`base = 2**(2**(-scale))`) |
  | Tail-latency accuracy | Blind outside configured range; coarse between wide boundaries | Preserves relative precision across orders of magnitude without manual tuning |
  | Downscaling / merging | Incompatible if two services choose different bucket arrays | Perfect subsetting: higher-scale buckets fold cleanly into lower scales |
  | Wire & storage cost | One time series per bucket (`le` label) | Single sparse native histogram sample (protobuf / OTLP) |
  | Ecosystem compatibility | Universal (Prometheus text & OpenMetrics) | Supported in Prometheus native protobuf & OTLP; scale valid in `[-4, 8]` for Prometheus |
