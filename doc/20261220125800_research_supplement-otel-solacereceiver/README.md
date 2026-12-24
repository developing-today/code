# Research Supplement: OpenTelemetry Collector Contrib -- `solacereceiver`

- **Batch**: `21513-b443` (`offset-producer-seat`)
- **Cells**: `G586-G588` (Track G -- OpenTelemetry Collector Contrib Receivers)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [Go Package: `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/solacereceiver`](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/solacereceiver)
  - [OpenTelemetry Collector Contrib #10572: New component: Solace Receiver](https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/10572)
  - [Solace Docs: Distributed Tracing Receiver](https://docs.solace.com/Features/Distributed-Tracing/Distributed-Tracing-Receiver.md)

## 1. Architecture and Ingestion Model

`solacereceiver` ingests distributed-tracing Guaranteed Messages from a Solace PubSub+ event broker over AMQP and translates them into OpenTelemetry trace spans for downstream collector pipelines. The Collector and receiver run outside the event broker and bind to a non-exclusive telemetry queue so multiple collector instances can scale horizontally across brokers and microservices.

## 2. Configuration and Authentication

A receiver instance requires:

- **Event broker URL**: Includes the AMQP port for the target Message VPN (e.g., `myHost-primary:5671`).
- **Telemetry queue name**: The broker queue supplying trace messages.
- **Authentication mechanism**:
  - `sasl_plain_text`: `username` and `password` (both required).
  - `sasl_xauth2`: `username` and `bearer` OAuth token (both required).
  - `sasl_external`: TLS client certificate authentication requiring `cert_file` and `key_file` in `tls` config.

## 3. Flow Control and Receiver Observability

- **Delayed Retry Flow Control**: By default, `solacereceiver` applies a delayed retry back-pressure policy (default timeout `10ms`, configurable via `flow_control.delayed_retry.delay`) whenever a downstream pipeline returns a non-terminal error such as memory pressure or backend unavailability.
- **Synchronous vs Asynchronous Pipelines**: Synchronous pipelines avoid intermediate batch buffering for stronger delivery integrity and direct error propagation, whereas asynchronous pipelines trade error visibility for higher trace throughput.
- **Connection & Upgrade Metrics**: The receiver reports lifecycle state (`0` starting, `1` connecting, `2` connected, `3` idle, `4` terminating, `5` terminated) and `solacereceiver/need_upgrade` (`1` indicates protocol/schema incompatibility with broker trace messages requiring a receiver upgrade).

## 4. Verification & Design Takeaways for Spec-Gen

- Config-schema validators for `solacereceiver` should enforce mutual authentication completeness (`sasl_external` requires TLS `cert_file` + `key_file`) and validate `flow_control.delayed_retry.delay` durations.
- Operational runbooks should alert on `solacereceiver/need_upgrade == 1` (often paired with idle state `3`) so broker upgrades do not silently halt trace ingestion.
