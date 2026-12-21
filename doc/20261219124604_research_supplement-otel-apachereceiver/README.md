# Research Supplement: OpenTelemetry Collector `apachereceiver`

- **Batch**: `21513-b395` (Track G, cells `G523-G525`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `apachereceiver` README: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/apachereceiver/README.md>
  - OpenTelemetry Collector Contrib `apachereceiver` metrics documentation: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/apachereceiver/documentation.md>

## 1. Scraping Model and Default Configuration

`apachereceiver` is a Beta-stability metrics receiver in `opentelemetry-collector-contrib` that scrapes Apache HTTP Server's `mod_status` machine-readable endpoint:

- **`endpoint`**: Defaults to `http://localhost:8080/server-status?auto`.
- **`collection_interval`**: Defaults to `10s`.
- **`initial_delay`**: Defaults to `1s`.

## 2. Emitted Metrics and Feature-Gate Migration

- **Default Metrics**: Includes `apache.current_connections`, `apache.connections.async`, `apache.scoreboard`, `apache.uptime`, `apache.workers`, `apache.request.count`, and worker gauges/counts (`apache.worker.active`, `apache.worker.limit`, `apache.worker.status`).
- **Opt-In Metrics**: Optional rate metrics such as `apache.request.rate` and `apache.traffic.rate` can be enabled via metric configuration.
- **3-Phase Metric Rename Migration**: Supports transitioning between legacy and updated metric formats via alpha feature gates `receiver.apache.enableNewFormatMetrics` and `receiver.apache.disableOldFormatMetrics`, allowing operators to dual-emit during dashboard and alert migration before disabling legacy series.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the OpenTelemetry Collector Contrib URLs resolve.
