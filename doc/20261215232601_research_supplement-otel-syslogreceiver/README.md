# OpenTelemetry Collector `syslogreceiver`: Protocols, Framing, and Operator Pipelines

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track G (`G298`-`G300`)
- **Batch**: `21513-b227` (`code-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

The OpenTelemetry Collector Contrib `syslogreceiver` ingests syslog messages over TCP or UDP, parses RFC-compliant headers and timestamps, and converts each message into the OpenTelemetry Log Data Model via an embedded Stanza operator pipeline. This note summarizes transport framing, protocol parsing options, concurrency controls, and operational failure modes.

## 2. Protocol Modes and Timestamp Parsing

`syslogreceiver` requires an explicit `protocol` setting:

| `protocol` | Wire Standard              | Timestamp & Header Notes                                                                                                                                                                                       |
| ---------- | -------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `rfc5424`  | RFC 5424 (Syslog Protocol) | Parses PRI, version, RFC 3339 timestamp, hostname, app-name, procid, msgid, structured data (`[sd-id k="v"]`), and message body.                                                                               |
| `rfc3164`  | RFC 3164 (BSD Syslog)      | Legacy `Mmm dd hh:mm:ss` timestamp lacks a timezone; `location` (IANA TZ, default `UTC`) supplies the zone. Optional `allow_rfc3339_timestamp` and `allow_second_fractions` relax parsing for hybrid emitters. |
| `none`     | Experimental pass-through  | Keeps message payload raw in the body while still applying transport framing (such as octet counting) and decoding a leading PRI header (e.g., `<34>`) when present.                                           |

- **Missing PRI headers**: By default, messages lacking a `<PRI>` prefix trigger a parse error. Allowing PRI-less messages requires `enable_octet_counting: false`.
- **Facility and severity**: Decoded from `<PRI>` (`facility = PRI / 8`, `severity = PRI % 8`) into OTel log severity fields and attributes.

## 3. Transport, Framing, and TLS

- **TCP (`tcp.listen_address`)**: Supports `max_log_size` (e.g., `1MiB`) and RFC 6587 framing:
  - **Octet Counting (`enable_octet_counting: true`)**: Prefixes each frame with byte length and space (`<len> <syslog-msg>`), eliminating ambiguity for multiline payloads.
  - **Non-Transparent Framing (`non_transparent_framing_trailer`)**: Delimits messages with `LF` or `NUL` (valid for `rfc5424` over TCP only).
- **TLS (RFC 5425)**: Configured under `tcp.tls` with `cert_file`, `key_file`, `client_ca_file` (mutual TLS), and `min_version` (e.g., `"1.2"`), typically listening on port `6514`.
- **UDP (`udp.listen_address`)**: Each datagram is treated as one log entry unless `multiline` (`line_start_pattern` or `line_end_pattern`, mutually exclusive) is configured; multiline detection operates strictly within a single UDP packet.
- **UDP Async Pipeline**: `udp.async` tunes `readers` (goroutines reading the socket into an internal channel), `processors` (goroutines parsing and forwarding downstream), and `max_queue_length` to absorb packet bursts without kernel socket drops.

## 4. Stanza Operators and Backpressure

- **Operators (`operators`)**: Chained Stanza operators (e.g., `regex_parser`, `key_value_parser`, `move`, `add`) transform parsed fields before emission. Each operator defines `type` and, when a type is repeated, a unique `id` (with optional `output` routing).
- **Retry on Failure (`retry_on_failure`)**: Disabled by default; when `enabled: true`, pauses reading and retries downstream export starting at `initial_interval` (default `1s`) up to `max_elapsed_time` (dropping the batch once exceeded, or retrying indefinitely if `0`).
- **Round-Trip Interoperability**: Designed to pair cleanly with `syslogexporter` (`rfc5424` / `rfc3164` over TCP, UDP, or Unix sockets) so relayed syslog records retain structure.

## 5. Engineering Checklist

1. Prefer `tcp` + `enable_octet_counting: true` + TLS (`6514`) over UDP (`514`) for loss-sensitive or multiline syslog streams; bind non-privileged ports (e.g., `5140`/`6514`) when running rootless.
2. Always set `location` explicitly for `rfc3164` sources that emit local wall-clock timestamps without offsets.
3. Size `udp.async.readers`, `processors`, and `max_queue_length` alongside OS `SO_RCVBUF` when ingesting high-PPS network-device UDP syslog.
4. Keep `retry_on_failure.max_elapsed_time` bounded when downstream exporters can stall so upstream TCP senders do not block indefinitely.

## 6. Primary Sources

- OpenTelemetry Collector Contrib `syslogreceiver` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/syslogreceiver/README.md
- OpenTelemetry Collector Contrib `syslogexporter` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/exporter/syslogexporter/README.md
  | `protocol` | Wire Standard | Timestamp & Header Notes |
  | --- | --- | --- |
  | `rfc5424` | RFC 5424 (Syslog Protocol) | Parses PRI, version, RFC 3339 timestamp, hostname, app-name, procid, msgid, structured data (`[sd-id k="v"]`), and message body. |
  | `rfc3164` | RFC 3164 (BSD Syslog) | Legacy `Mmm dd hh:mm:ss` timestamp lacks a timezone; `location` (IANA TZ, default `UTC`) supplies the zone. Optional `allow_rfc3339_timestamp` and `allow_second_fractions` relax parsing for hybrid emitters. |
  | `none` | Experimental pass-through | Keeps message payload raw in the body while still applying transport framing (such as octet counting) and decoding a leading PRI header (e.g., `<34>`) when present. |
