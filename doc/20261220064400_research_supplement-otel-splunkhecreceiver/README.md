# Research Supplement: OpenTelemetry Collector Contrib `splunkhecreceiver`

- **Batch**: `21513-b431` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G571-G573`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - Go Package Reference (`splunkhecreceiver`, v0.167.0): https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/splunkhecreceiver

## 1. Component Scope and Stability

`splunkhecreceiver` (`receiver/splunkhecreceiver`) ingests Splunk HTTP Event Collector (HEC) payloads into OpenTelemetry Collector pipelines with **beta** stability for both **metrics** and **logs**:

- **JSON HEC Events**: Accepted on any configured path for logs and metrics.
- **Raw Log Payloads**: Accepted as end-of-line-separated raw text on `raw_path` (logs only).

## 2. Configuration Surface

### Required Setting

- `endpoint` (default: `localhost:8088`): Bind address and port for the HEC HTTP/HTTPS listener.

### Optional Settings

- `access_token_passthrough` (default: `false`): Preserves the incoming Splunk authorization token header as the `com.splunk.hec.access_token` metric resource attribute (pairs with the Splunk HEC exporter's matching option to retain datapoint origin).
- `tls_settings`: Optional `configtls` server configuration; both `cert_file` and `key_file` are required when enabling TLS.
- `raw_path` (default: `/services/collector/raw`) and `splitting` (default: `"line"`, also accepts `"none"`): Controls raw log ingestion path and line-splitting behavior.
- `health_path` (default: `/services/collector/health`): HTTP health check endpoint.
- `hec_metadata_to_otel_attrs`: Maps HEC metadata fields to OpenTelemetry attributes:
  - `source` -> `com.splunk.source`
  - `sourcetype` -> `com.splunk.sourcetype`
  - `index` -> `com.splunk.index`
  - `host` -> `host.name`
- `ack`: Optional indexer acknowledgment integration specifying `extension` (ack extension ID; disabled if blank) and `path` (default: `/services/collector/ack`).

## 3. Operational and Security Notes

- Keep `access_token_passthrough: false` unless downstream pipelines explicitly require token forwarding and scrub or restrict access to telemetry containing `com.splunk.hec.access_token`.
- Enable `tls_settings` (`cert_file` + `key_file`) whenever exposing the HEC listener beyond localhost.

## 4. Verification Checklist (Integrator)

- Confirm the `pkg.go.dev` URL above resolves cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero secret literals.
