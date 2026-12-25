# Research Supplement: OpenTelemetry Collector Contrib -- `udplogreceiver` (`udp_log`)

- **Track / Cells**: Track G (`G802-G804`)
- **Batch**: `21513-b607` (`code-producer-seat`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `udplogreceiver` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/udplogreceiver/README.md
  - Go Package Documentation: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/udplogreceiver

## 1. Component Role and Pipeline Integration

The `udplogreceiver` (`udp_log`) component in `opentelemetry-collector-contrib` ingests raw log payloads delivered over UDP datagrams and emits them into the OpenTelemetry Collector `logs` pipeline. It is built on the Collector's Stanza log-ingestion framework, enabling downstream log parsing operators (regex, JSON, severity, timestamp extraction) directly within the receiver configuration.

## 2. Core Configuration Surface

Key configuration parameters documented for `udp_log` include:

- **`listen_address`**: Host and UDP port binding (for example, `"0.0.0.0:54525"`) where the receiver listens for incoming datagrams.
- **`add_attributes`**: Boolean controlling whether network peer metadata attributes (source IP/port, host metadata) are attached to emitted log records.
- **`resolve_names`**: Boolean controlling whether reverse DNS hostname resolution is performed on sender addresses (defaults to `false`).
- **`one_log_per_packet`**: Configuration option intended to treat each incoming UDP datagram as a single log entry rather than splitting on embedded newlines (note: tracked upstream for edge-case behavior in Contrib issue #49054).

## 3. Operational and Reliability Considerations

1. **Synchronous DNS lookup latency**: Enabling reverse name resolution / peer attribute enrichment (`add_attributes` / `resolve_names`) can trigger synchronous DNS lookups on the UDP receive path (flagged upstream in Contrib weekly issue tracking #52631). High-throughput deployments should keep `resolve_names: false` to avoid blocking packet ingestion and causing kernel UDP receive-buffer drops.
2. **UDP transport semantics**: Because UDP provides no built-in delivery guarantee, congestion control, or message framing beyond a single datagram MTU, operators ingesting critical audit logs should size OS socket receive buffers appropriately and evaluate TCP/TLS or OTLP receivers where lossless delivery is required.
