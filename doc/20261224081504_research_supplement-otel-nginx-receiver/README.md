# OpenTelemetry Collector `nginxreceiver` Metrics and Configuration

- **Track / Cells**: Track G (`G823-G825`)
- **Batch**: `21513-b623`
- **Primary Sources**:
  - [OpenTelemetry Collector Contrib -- NGINX Receiver README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/nginxreceiver/README.md)
  - [OpenTelemetry Collector Contrib -- NGINX Receiver Documentation](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/nginxreceiver/documentation.md)

## Overview

The `nginxreceiver` in `opentelemetry-collector-contrib` (stability: `beta` for metrics) scrapes operational metrics from an NGINX HTTP server via the built-in `ngx_http_stub_status_module` status endpoint.

## Configuration Parameters

```yaml
receivers:
  nginx:
    endpoint: "http://localhost:80/status"
    collection_interval: 10s
    initial_delay: 1s
```

- **`endpoint`** (required; default `http://localhost:80/status`): URL of the NGINX `ngx_http_stub_status_module` endpoint.
- **`collection_interval`** (optional; default `10s`): Scraping interval formatted as a Go `time.ParseDuration` string (`ns`, `us`, `ms`, `s`, `m`, `h`).
- **`initial_delay`** (optional; default `1s`): Delay before the receiver begins its first scrape cycle.

## Default Emitted Metrics

All four core metrics are emitted by default and can be individually toggled via `metrics: <metric_name>: enabled: false`:

1. **`nginx.connections_accepted`**: Cumulative count of accepted client connections.
2. **`nginx.connections_handled`**: Cumulative count of handled connections (normally equals `nginx.connections_accepted` unless resource limits such as `worker_connections` are reached).
3. **`nginx.connections_current`**: Current number of active client connections (broken down by state such as reading, writing, waiting).
4. **`nginx.requests`**: Cumulative count of client requests processed by the server since startup.

## Relevance to `developing-today/code`

Establishes a clean baseline for NGINX ingress/reverse-proxy observability pipelines, saturation detection (`connections_handled < connections_accepted`), and OpenTelemetry Collector receiver configuration.
