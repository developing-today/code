# Research Supplement: OpenTelemetry Collector Contrib -- `influxdbreceiver`

- **Track / Slice**: Track G (`G637-G639`)
- **Batch**: `21513-b481` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _InfluxDB Receiver_ (`github.com/open-telemetry/opentelemetry-collector-contrib/receiver/influxdbreceiver`), `https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/influxdbreceiver` (conversion schema: `https://github.com/influxdata/influxdb-observability`; schema detection edge case: `https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/30433`)

## 1. Purpose and HTTP Ingestion Surface

`influxdbreceiver` (stability: **beta** for metrics) ingests metrics formatted in **InfluxDB Line Protocol** (e.g., emitted by Telegraf agents or legacy InfluxDB clients) and converts them into OpenTelemetry metrics:

- **Supported Write Endpoints**:
  - `/write` (InfluxDB 1.x compatibility)
  - `/api/v2/write` (InfluxDB 2.x compatibility)
- **Query Parameters**:
  - `precision` (optional, defaults to `ns`).
  - `db` / `rp` (InfluxDB 1.x) and `org` / `bucket` (InfluxDB 2.x) are accepted on the wire and ignored.
- **HTTP Status Semantics**:
  - `204 No Content`: write accepted.
  - `400 Bad Request`: permanent payload/parse failure (details in response body).
  - `500 Internal Server Error`: retryable server-side failure.

## 2. Configuration and Schema Auto-Detection

`Config` embeds `confighttp.ServerConfig` (`mapstructure:",squash"`) with a default listening `endpoint` of `localhost:8086`:

```yaml
receivers:
  influxdb:
    endpoint: 0.0.0.0:8080
```

At parse time, the receiver automatically detects the InfluxDB-to-OpenTelemetry conversion schema (implemented in `influxdata/influxdb-observability`):

- **Default Gauge Fallback**: Points that do not match a structured Prometheus/OTel histogram or summary schema have their numeric fields mapped to gauges.
- **Histogram Field Typing Pitfall**: Measurements containing `sum` or `count` fields trigger automatic histogram schema detection, which expects `count` as `float64`; supplying an integer `count` field causes the point to fail histogram parsing and be dropped (`opentelemetry-collector-contrib#30433`).

## 3. Specification-Generation Relevance

1. **Dual-Version Wire Compatibility**: Serving both `/write` and `/api/v2/write` while ignoring storage-routing query parameters (`db`/`rp`/`org`/`bucket`) cleanly decouples protocol ingestion from backend storage topology.
2. **Explicit vs. Heuristic Schema Detection**: Heuristic type inference (like treating `count`/`sum` as histograms) requires strict field-type documentation to avoid silent data drops on non-histogram metrics.
