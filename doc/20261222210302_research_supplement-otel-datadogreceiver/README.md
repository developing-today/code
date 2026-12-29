# OpenTelemetry Collector Contrib: `datadogreceiver`

- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Batch / Cells**: `21513-b553` / Track G (`G733-G735`)
- **Primary Sources**:
  - [datadogreceiver README -- opentelemetry-collector-contrib](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/datadogreceiver/README.md)
  - [datadogreceiver Go package documentation](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/datadogreceiver)
  - [datadogreceiver receiver.go source](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/datadogreceiver/receiver.go)

## 1. Purpose and Signal Stability

`datadogreceiver` (`github.com/open-telemetry/opentelemetry-collector-contrib/receiver/datadogreceiver`) translates telemetry emitted by Datadog APM tracers and Datadog Agents into OpenTelemetry signals (`traces`, `metrics`, and `logs`, currently at **alpha** stability) so existing Datadog-instrumented workloads can forward telemetry into OpenTelemetry-compatible backends without immediate application reinstrumentation.

## 2. Key Configuration & Feature Gates

- **HTTP Server & Cache Controls**:
  - `read_timeout` (default `60s`): HTTP server read timeout.
  - `trace_id_cache_size` (default `100`): LRU cache mapping 64-bit Datadog trace IDs to reconstructed 128-bit OpenTelemetry trace IDs.
  - `idle_series_timeout` (default `0s`, disabled) and `idle_series_cleanup_interval` (default `5m`): Evicts stale metric series (metric name + unique tags) from memory in high-cardinality environments such as ephemeral pods. When enabled, `idle_series_timeout` should exceed the slowest metric/cronjob emission interval (e.g., `>= 60m` for a 30-minute job) to avoid resetting start timestamps.
- **128-Bit Trace ID Reconstruction (`receiver.datadogreceiver.Enable128BitTraceID`)**: Enabled by default; concatenates Datadog's lower 64-bit `TraceID` with the upper 64-bit `_dd.p.tid` tag so spans correlate with native OpenTelemetry spans. Disabling the gate falls back to zero-padded 64-bit trace IDs.
- **Multi-Tag Parsing (`receiver.datadogreceiver.EnableMultiTagParsing`)**: When enabled, repeated tags with the same key (e.g., `["env:a", "env:b"]`) are stored as a slice (`{env = [a, b]}`).

## 3. Protocol Endpoints & Signal Translation Notes

- **v1 Trace Protocol (`traces.enable_v1_endpoint`, default `false`)**: Serves `/v1.0/traces` and advertises it on `/info`. Preserves native attribute types (`bool`, `int`, `double`, `bytes`, `array`, `map`) and full 128-bit trace IDs directly, and sets span kind solely on the OpenTelemetry span kind field rather than duplicating a `span.kind` attribute. Traces forwarded in v1 format by a Datadog Agent on `/api/v0.2/traces` (default since Agent 7.84.0) are always accepted without enabling `enable_v1_endpoint`, restoring span links, span events, and span kind.
- **Default Translated Attributes**:
  - `dd.span.Resource`: Preserves the Datadog resource name separately from the span name.
  - `datadog.metric.as_type`: Set to `rate` on data points from Datadog rate series so a downstream Datadog exporter can distinguish rate series from count series after translation to a delta `Sum`.
- **Log Field Precedence**: Inner reserved attributes override the agent envelope (`message` -> log body; `status`/`level`/`severity` -> severity; `timestamp`/`@timestamp`/`date` -> emit timestamp).
- **Metric Temporality**: Datadog emits delta temporality; backends requiring cumulative temporality need a `deltatocumulative` processor in the Collector pipeline.
