# Research Supplement: OpenTelemetry Collector Contrib -- rabbitmqreceiver

- **Batch**: `21513-b391` (Track G, cells `G517-G519`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `rabbitmqreceiver` README: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/rabbitmqreceiver/README.md>
  - `rabbitmqreceiver` Metadata Schema: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/rabbitmqreceiver/metadata.yaml>
  - `rabbitmqreceiver` Metrics Documentation: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/rabbitmqreceiver/documentation.md>

## 1. Architecture and Collection Mechanism

`rabbitmqreceiver` scrapes operational telemetry from a RabbitMQ node via the HTTP-based RabbitMQ Management Plugin (`https://www.rabbitmq.com/management.html`). It translates queue-level and node-level broker statistics into OpenTelemetry metrics for downstream OTLP or Prometheus pipelines.

## 2. Core Configuration Parameters

- **`endpoint`** (default: `http://localhost:15672`): Base URL of the RabbitMQ Management HTTP API.
- **`username` / `password`**: Credentials for the management API; passwords should be injected via environment expansion (e.g., `${env:RABBITMQ_PASSWORD}`) rather than hardcoded in collector configs.
- **`collection_interval`**: Polling cadence for scraping management API endpoints (commonly configured to `10s` or `30s` depending on queue cardinality).
- **`metrics`**: Per-metric toggle map defined by `metadata.yaml` allowing optional development-stability metrics (such as `rabbitmq.node.uptime` in `ms`) to be selectively enabled or disabled.

## 3. Operational Considerations

- Scraping high-cardinality clusters (thousands of queues/vhosts) increases load on the RabbitMQ management plugin; tune `collection_interval` and metric filters accordingly.
- Prefer least-privilege monitoring accounts scoped to read-only management access over default administrator credentials.

## 4. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the OpenTelemetry Collector Contrib URLs resolve.
