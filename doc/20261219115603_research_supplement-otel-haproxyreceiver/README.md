# Research Supplement: OpenTelemetry Collector Contrib -- haproxyreceiver

- **Batch**: `21513-b393` (Track G, cells `G520-G522`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `haproxyreceiver` Metrics Documentation: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/haproxyreceiver/documentation.md>
  - Go Package Reference (`haproxyreceiver`): <https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/haproxyreceiver>

## 1. Collection Mechanism and Configuration

`haproxyreceiver` (beta stability for metrics) polls an HAProxy process periodically over either a local UNIX domain socket (`file:///var/run/haproxy.ipc`) or an HTTP stats endpoint (`http://127.0.0.1:8080/stats`).

- **`endpoint` (required)**: Local socket path or HTTP stats URL.
- **`collection_interval` (optional)**: Scrape cadence (default `1m`).
- **`initial_delay` (optional)**: Startup delay before the first scrape (default `1s`).
- **`metrics`**: Selective per-metric enable/disable map matching `documentation.md`.

## 2. Default vs. Optional Metrics

- **Default Metrics**: Include `haproxy.connections.errors` (`econ`), `haproxy.connections.rate` (`conn_rate`), `haproxy.connections.retries` (`wretr`), `haproxy.requests.queued` (`qcur`), `haproxy.requests.redispatched` (`wredis`), `haproxy.requests.total` (`req_tot` and `hrsp_1xx`..`hrsp_5xx`/`hrsp_other`), `haproxy.server_selected.total` (`lbtot`), `haproxy.sessions.average` (`ttime`), and `haproxy.sessions.rate` (`rate`).
- **Optional Metrics (opt-in)**: Include `haproxy.active` (`act`), `haproxy.backup` (`bck`), `haproxy.clients.canceled` (`cli_abrt`), compression counters (`comp_byp`, `comp_rsp`, `comp_in`, `comp_out`), `haproxy.connections.average_time` (`ctime`), `haproxy.connections.total` (`conn_tot`), `haproxy.downtime`, and `haproxy.failed_checks` (`chkfail`).

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the OpenTelemetry and pkg.go.dev URLs resolve.
