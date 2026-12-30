# OpenTelemetry Collector Contrib: HAProxy Receiver (`haproxyreceiver`)

- **Primary Source**: [Go Package Documentation -- `haproxyreceiver`](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/haproxyreceiver) and [OpenTelemetry Collector Explorer -- HAProxy Receiver](https://explorer.opentelemetry.io/collector/components/contrib/haproxyreceiver?type=receiver&version=0.160.0)
- **Batch / Track**: `21513-b621` / Track G (`G820-G822`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Scope and Collection Architecture

The OpenTelemetry Collector Contrib `haproxyreceiver` (module `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/haproxyreceiver`, Apache-2.0) periodically polls an HAProxy process to collect load-balancer metrics such as connection rates and request counts. It exposes a standard Collector `receiver.Factory` via `NewFactory()` and validates receiver configuration via `Config.Validate()`.

## 2. Core Configuration Options

- **`endpoint` (required)**:
  - Specifies the HAProxy communication endpoint. Supports either a local Unix domain socket URI (for example, `file:///var/run/haproxy.ipc`) or an HTTP stats URL (for example, `http://127.0.0.1:8080/stats`).
- **`collection_interval` (optional, default `1m`)**:
  - Controls the periodic scraping cadence for polling HAProxy statistics.
- **`initial_delay` (optional, default `1s`)**:
  - Defines how long the receiver waits after Collector startup before executing the first scrape.
- **Selective Metric Enablement (`metrics`)**:
  - Individual metrics can be explicitly enabled or disabled under `metrics:` (for example, `haproxy.connection_rate: { enabled: false }` or `haproxy.requests: { enabled: true }`) to control cardinality and backend ingestion cost.

## 3. Operational Takeaways

- **Socket vs. HTTP Transport**: Preferring a local Unix socket (`file:///...`) on co-located Collectors avoids exposing the HAProxy stats interface over TCP, whereas the HTTP stats URL supports remote or sidecar scraping when properly firewalled.
- **Cardinality Control**: Pairing an appropriate `collection_interval` with selective `metrics:` toggles keeps high-fanout HAProxy backend pools within telemetry budgets.
