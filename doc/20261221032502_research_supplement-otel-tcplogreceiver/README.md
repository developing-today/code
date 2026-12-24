# Research Supplement: OpenTelemetry Collector Contrib -- TCP Log Receiver (`tcplogreceiver`)

- **Batch**: `21513-b472` (`code-producer-seat`, Track G, cells `G625-G627`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _TCP Log Receiver (`receiver/tcplogreceiver/README.md`)_ (`https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/tcplogreceiver/README.md`)

## 1. Purpose and Component Naming

The OpenTelemetry Collector Contrib **TCP Log Receiver** (`tcp_log`; deprecated alias `tcplog` still accepted) ingests structured or unstructured log streams over TCP connections and emits OpenTelemetry log records into a Collector logs pipeline. It complements `udplogreceiver` when reliable ordered delivery, TLS/mTLS transport encryption, or multiline framing over persistent TCP streams is required.

## 2. Core Configuration Parameters

- **`listen_address`** (required): Socket address in `<ip>:<port>` format (e.g., `0.0.0.0:54525`).
- **`max_log_size`** (default: `1MiB`): Upper bound on a single log entry before failing, protecting the Collector against unbounded memory allocation from malformed or runaway streams.
- **`max_connections`** (default: `0`, unlimited): Maximum number of concurrent open TCP connections.
- **`connection_idle_timeout`** (default: `0`, disabled): Maximum idle duration before the receiver closes an inactive TCP connection.
- **`one_log_per_packet`** (default: `false`): Skips stream tokenization when each TCP read contains one complete log record and `multiline` is unused, improving throughput.
- **`encoding`**: Character encoding for incoming bytes (including `utf-8`, or `nop` to treat the stream as raw bytes with no encoding validation).
- **`add_attributes`** (default: `false`): Attaches semantic-convention `net.*` transport attributes to emitted log records.
- **`attributes` / `resource`**: Static or expression-evaluated string maps attached as log attributes or resource attributes.

## 3. Transport Security (TLS), Multiline Framing, and Operators

- **TLS Configuration (`tls`)**: Disabled by default (`nil`). Supports server-side TLS (`cert_file`, `key_file`) and optional mutual TLS client verification (`ca_file`, `client_ca_file`) following OpenTelemetry Collector `configtls` conventions.
- **Multiline (`multiline`)**: Groups multi-line log messages (such as stack traces) into a single log record. Requires **exactly one** of `line_start_pattern` or `line_end_pattern` (regex), with optional `omit_pattern` to strip the delimiter pattern from emitted records.
- **Operators (`operators`)**: Stanza-based processing pipeline (parsers and general-purpose operators chained sequentially). Each operator declares a `type` and optional unique `id` (required when repeating the same operator `type`), with optional `output` routing to direct records to a specific downstream operator.
- **Backpressure (`retry_on_failure`)**: Optional retry block (`enabled` default `false`, `initial_interval: 1s`, `max_interval: 30s`, `max_elapsed_time: 5m`) to retry failed downstream batch exports before discarding.

## 4. Relevance to Telemetry Config Validation

For Collector pipeline spec-generation and config linting (`developing-today/code`):

- Require `listen_address` and reject configs setting both `line_start_pattern` and `line_end_pattern` simultaneously in `multiline`.
- Validate unique `id` values whenever duplicate operator `type` entries appear in `operators`.
- Recommend non-zero `max_connections` and `connection_idle_timeout` alongside `tls` for internet-facing or multi-tenant TCP log ingestion.
