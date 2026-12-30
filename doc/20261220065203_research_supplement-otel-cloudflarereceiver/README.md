# Research Supplement: OpenTelemetry Collector Contrib -- Cloudflare Receiver (`cloudflarereceiver`)

- **Batch / Track**: `21513-b447` / Track G (`G592-G594`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Go package reference: `https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/cloudflarereceiver`
  - Component catalog entry: `https://explorer.opentelemetry.io/collector/components/contrib/cloudflarereceiver?type=receiver&version=0.160.0`

## 1. Overview and Stability

`cloudflarereceiver` is an OpenTelemetry Collector Contrib receiver that ingests logs pushed over HTTPS from Cloudflare Logpush jobs into an OpenTelemetry logs pipeline.

- **Signal & Stability**: `logs` (alpha).
- **Prerequisite**: Requires a Cloudflare zone/account with Logpush enabled (originally Enterprise plan level) and a valid CA-signed TLS certificate on the collector endpoint (or upstream TLS terminator) so Cloudflare's Logpush job validation test message succeeds at job creation time.

## 2. Wire Format and Dataset Handling

- **NDJSON Expectation**: Expects uploaded logs in newline-delimited JSON (`ndjson`) format with no custom template, prefix, suffix, or delimiter overrides in Cloudflare's `output_options`.
- **Supported `output_options`**: Only `field_names`, `timestamp_format`, `sample_rate`, and `CVE-2021-44228` are supported by the receiver.
- **Dataset Flexibility**: Built primarily around Cloudflare's `http_requests` dataset, while supporting other Cloudflare Logpush datasets when `timestamp_field` is configured to point to the appropriate timestamp key so log records receive accurate timestamps.

## 3. Attribute Mapping and Go API Surface

- **`attributes` Mapping**: Allows mapping selected string, boolean, integer, float, or array fields from incoming JSON log records onto OpenTelemetry log record attributes without removing those fields from the log message.
- **Default Auto-Ingestion**: When the `attributes` configuration map is left empty, the receiver automatically ingests all fields from incoming log messages as attributes using their original field names.
- **Go Entrypoints**: Exposes `NewFactory() receiver.Factory`, `Config`, `(*Config).Validate() error`, and `LogsConfig`.

## 4. Operational and Pipeline Relevance

- **TLS Validation Check**: Because Cloudflare sends a test payload during Logpush job creation, job creation failures typically indicate TLS certificate chain or endpoint reachability issues rather than log parsing errors.
- **Schema Governance**: Explicitly enumerating `attributes` in high-volume edge pipelines prevents unbounded attribute cardinality when Cloudflare adds fields to a dataset.
