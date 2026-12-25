# Research Supplement: OpenTelemetry Collector Contrib TCP Log Receiver (`tcplogreceiver`)

- **Batch**: `21513-b609` (`Track G`, cells `G805-G807`)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**:
  - OpenTelemetry Collector Contrib `tcplogreceiver` README -- https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/tcplogreceiver/README.md

## 1. Role and Core Network Settings

The `tcp_log` receiver (`receiver/tcplogreceiver`) ingests streaming log lines over TCP sockets and converts them into OpenTelemetry log records.

- `listen_address` (required): `<ip>:<port>` socket address to bind.
- `max_log_size` (default `1MiB`): upper bound on a single log entry before failing, protecting collector memory against unbounded frames.
- `max_connections` (default `0`, unlimited): caps concurrent open TCP connections.
- `connection_idle_timeout` (default `0`, disabled): closes idle TCP sockets after the configured duration.
- `add_attributes` (default `false`): attaches `net.*` semantic-convention attributes describing the TCP peer/connection.
- `tls` (disabled by default): standard OpenTelemetry `configtls` server settings (`cert_file`, `key_file`, `ca_file`, `client_ca_file` for mutual TLS verification).

## 2. Framing, Encoding, and Operator Pipelines

- `one_log_per_packet` (default `false`): skips log tokenization when each TCP packet carries a single log record and `multiline` is unused, reducing CPU overhead.
- `multiline`: configures either `line_start_pattern` or `line_end_pattern` (mutually exclusive) to reassemble multi-line records such as stack traces, with optional `omit_pattern` to strip boundary markers.
- `encoding`: supports text encodings such as `utf-8` as well as `nop` (raw byte stream with no encoding validation).
- `attributes` and `resource`: static key-value maps (supporting string expressions) injected onto every emitted log entry or resource.
- `operators`: ordered Stanza parser and general-purpose operator chain; each operator specifies `type`, an optional unique `id` (required when reusing the same `type`), and optional `output` routing.

## 3. Backpressure and Retry Semantics

`retry_on_failure` (default `enabled: false`) pauses reading when downstream pipeline components return errors and retries the current batch with exponential backoff controlled by `initial_interval` (default `1s`), `max_interval` (default `30s`), and `max_elapsed_time` (default `5m`; `0` retries indefinitely; otherwise data is discarded once elapsed).
