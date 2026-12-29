# Research Supplement: OpenTelemetry Collector Contrib -- `udplogreceiver` (G622-G624)

- **Batch / Track**: `21513-b470` / Track G (`G622-G624`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `udplogreceiver` README (`https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/udplogreceiver/README.md`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Component Overview

`udplogreceiver` (Alpha stability for logs) ingests raw log payloads over UDP using the Stanza `udp_input` operator pipeline and emits OpenTelemetry log records.

## 2. Key Configuration Knobs and Concurrency Model

| Parameter                | Default  | Behavior                                                                                                                               |
| ------------------------ | -------- | -------------------------------------------------------------------------------------------------------------------------------------- |
| `listen_address`         | required | UDP bind address (e.g., `0.0.0.0:54525`)                                                                                               |
| `one_log_per_packet`     | `false`  | Skips log tokenization when each datagram is a single record and `multiline` is unused, improving throughput                           |
| `multiline`              | unset    | Per-packet multiline splitting (`line_start_pattern` or `line_end_pattern`, optional `omit_pattern`); never spans across UDP datagrams |
| `add_attributes`         | `false`  | Attaches network attributes to each emitted log record                                                                                 |
| `resolve_names`          | `true`   | When `add_attributes: true`, controls reverse DNS lookups for host/peer names; set `false` to avoid synchronous DNS latency            |
| `async.readers`          | `1`      | Goroutines reading UDP sockets into the internal channel (when `async` block is configured; otherwise single-threaded synchronous)     |
| `async.processors`       | `1`      | Goroutines consuming from the internal channel and running Stanza operators                                                            |
| `async.max_queue_length` | `100`    | Bounded channel capacity; readers block when full                                                                                      |

### Network Semantic Conventions Feature Gate

When `add_attributes: true`, the feature gate `stanza.udp.useStableNetworkAttributes` toggles between:

- **Disabled (default)**: Deprecated `net.transport`, `net.host.ip`, `net.host.port`, `net.peer.ip`, `net.peer.port` (plus `net.host.name`, `net.peer.name` if `resolve_names: true`).
- **Enabled**: Stable `network.transport`, `network.local.address`, `server.port`, `network.peer.address`, `client.port` (plus `server.address`, `client.address` if `resolve_names: true`).

## 3. Specification and Design Implications for `developing-today/code`

1. **No Synchronous DNS on Hot Ingest Paths**: Defaulting `resolve_names: true` when network attributes are enabled can introduce blocking latency spikes; production log ingestors should disable reverse DNS by default or make it asynchronous.
2. **Datagram Boundary Realism**: Because UDP is message-oriented and unordered, multiline reassembly is strictly scoped to a single datagram; specs should explicitly state whether framing crosses packet boundaries.
