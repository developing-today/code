# Research Supplement: OpenTelemetry Collector Contrib `signalfxreceiver`

- **Batch / Cell**: `21513-b503` / Track G (`G667-G669`)
- **Primary Reference**: OpenTelemetry Collector Contrib -- `signalfxreceiver` (`https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/signalfxreceiver`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Role and Supported Pipelines

`signalfxreceiver` accepts telemetry formatted in the SignalFx (Splunk Infrastructure Monitoring) wire protocol over HTTP and converts it into OpenTelemetry Collector internal `pdata` representations:

- **Metrics pipeline (`pmetric.Metrics`)**: Ingests SignalFx datapoints posted to `/v2/datapoint` (default HTTP port `9943`).
- **Logs pipeline (`plog.Logs`)**: Ingests SignalFx custom events posted to `/v2/event` and translates them into OTLP log records.

## 2. Wire Formats, Endpoints, and Encoding

- **Default endpoint**: `localhost:9943` (configurable via standard `confighttp.ServerConfig`, supporting TLS, CORS, `max_request_body_size`, and gzip/deflate request decompression).
- **Content types**:
  - `application/x-protobuf` (SignalFx `DataPointUploadMessage` / `EventUploadMessage` protobuf payloads -- preferred for lower CPU and bandwidth overhead).
  - `application/json` (JSON map keyed by metric type: `gauge`, `counter`, `cumulative_counter`).
- **Response semantics**: Returns HTTP `200 OK` with `"OK"` JSON body on successful handoff to the next pipeline consumer; returns `400 Bad Request` on malformed payloads and `500`/`503` when downstream consumers report errors or backpressure.

## 3. SignalFx-to-OTLP Data Model Translation

- **Metric types**:
  - SignalFx `GAUGE` -> OTLP `Gauge` (`Int` or `Double` value).
  - SignalFx `CUMULATIVE_COUNTER` -> OTLP `Sum` with `AggregationTemporalityCumulative` and `IsMonotonic = true`.
  - SignalFx `COUNTER` -> OTLP `Sum` with `AggregationTemporalityDelta` and `IsMonotonic = true`.
- **Dimensions and timestamps**: SignalFx datapoint dimensions map directly to OTLP datapoint attributes (`pcommon.Map`). SignalFx millisecond timestamps are converted to nanosecond Unix epochs (`pcommon.Timestamp`); zero timestamps default to receiver ingestion time when omitted.
- **Events (`/v2/event`)**: Event category, event type, dimensions, and properties map into OTLP `LogRecord` attributes and body fields so downstream exporters (including `signalfxexporter` or OTLP backends) preserve full event fidelity.

## 4. Access Token Passthrough and Configuration

- **`access_token_passthrough`** (boolean, default `false`): When enabled, the receiver captures the incoming `X-SF-Token` HTTP header and attaches it as the resource attribute `com.splunk.signalfx.access_token`, allowing multi-tenant collectors to forward per-org tokens downstream.
- **Security and backpressure**: Bind to `127.0.0.1:9943` for host-local agents or enable `tls` when exposed on a network interface; pair with a `memory_limiter` processor and `batch` processor to guard against bursty SignalFx agent uploads.
