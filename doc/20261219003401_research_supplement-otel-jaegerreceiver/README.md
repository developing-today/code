# Research Supplement: OpenTelemetry Collector `jaegerreceiver` (G490-G492)

- **Batch**: `21513-b371` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _Jaeger Receiver_ (`receiver/jaegerreceiver/README.md`), https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/jaegerreceiver/README.md

## 1. Signal Scope and Explicit Protocol Activation

`jaegerreceiver` (stability: `beta` for `traces`) ingests trace spans encoded in legacy Jaeger wire formats into an OpenTelemetry Collector pipeline. Unlike receivers that open a default listener automatically, `jaegerreceiver` serves **no protocol by default**: at least one protocol entry must be explicitly declared under `protocols` for the receiver to start.

| Protocol Key     | Transport          | Default Endpoint  | Typical Producer                        |
| ---------------- | ------------------ | ----------------- | --------------------------------------- |
| `grpc`           | gRPC / Protobuf    | `localhost:14250` | Jaeger agents, modern Jaeger SDKs       |
| `thrift_binary`  | UDP Thrift Binary  | `localhost:6832`  | Legacy Jaeger clients via UDP           |
| `thrift_compact` | UDP Thrift Compact | `localhost:6831`  | Legacy Jaeger clients via compact UDP   |
| `thrift_http`    | HTTP Thrift Binary | `localhost:14268` | Direct-to-collector HTTP Jaeger clients |

Each protocol block accepts an optional `endpoint` override (for example `0.0.0.0:14260` when binding across container interfaces) plus Collector helper settings for gRPC, CORS, TLS, and mTLS.

## 2. UDP Ingestion Tuning (`thrift_binary` and `thrift_compact`)

UDP-based Jaeger ingestion is loss-prone under burst traffic unless buffer and worker parameters are tuned:

- `queue_size` (default `1000`): Maximum number of queued, unhandled UDP requests before drops occur.
- `max_packet_size` (default `65_000`): Maximum UDP datagram payload size in bytes.
- `workers` (default `10`): Number of concurrent worker goroutines draining the internal UDP server queue.
- `socket_buffer_size` (default `0`, OS default / no explicit override): Socket receive buffer size in bytes (`SO_RCVBUF`).

## 3. Remote Sampling Migration and Operational Takeaways

- **Remote Sampling Removal**: Support for serving Jaeger remote sampling strategies was removed from `jaegerreceiver` in v0.61.0; deployments requiring remote sampling endpoints must configure the dedicated `jaegerremotesampling` extension (available since v0.59.0).
- **Operational Guidance**:
  1. Prefer `grpc` (port `14250`) or `thrift_http` (port `14268`) over UDP Thrift protocols whenever clients can be reconfigured, avoiding silent UDP datagram truncation or queue overflow.
  2. Bind listeners to `localhost` by default (matching Collector security best practices) and enable TLS/mTLS when exposing `grpc` or `thrift_http` across untrusted networks.
  3. Treat `jaegerreceiver` as a transition bridge while migrating instrumented services to native OTLP (`otlp` receiver).
- **Primary Source**: OpenTelemetry Collector Contrib, _Jaeger Receiver_ (`receiver/jaegerreceiver/README.md`), https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/jaegerreceiver/README.md
  | Protocol Key | Transport | Default Endpoint | Typical Producer |
  | --- | --- | --- | --- |
  | `grpc` | gRPC / Protobuf | `localhost:14250` | Jaeger agents, modern Jaeger SDKs |
  | `thrift_binary` | UDP Thrift Binary | `localhost:6832` | Legacy Jaeger clients via UDP |
  | `thrift_compact` | UDP Thrift Compact | `localhost:6831` | Legacy Jaeger clients via compact UDP |
  | `thrift_http` | HTTP Thrift Binary | `localhost:14268` | Direct-to-collector HTTP Jaeger clients |
