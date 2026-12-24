# Research Supplement: OpenTelemetry Collector `zookeeperreceiver`

- **Batch**: `21513-b398` (Track G, cells `G526-G528`)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `zookeeperreceiver` README: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/zookeeperreceiver/README.md>
  - OpenTelemetry Collector Contrib Issue #20702 (incompatibility with ZooKeeper 3.6+ `PrometheusMetricsProvider` `mntr` output): <https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/20702>
  - OpenTelemetry Collector Contrib Issue #10898 (`server.state` and `zk.version` resource attributes): <https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/10898>

## 1. Scraping Protocol and Default Configuration

`zookeeperreceiver` is an Alpha-stability metrics receiver in `opentelemetry-collector-contrib` that scrapes an Apache ZooKeeper instance via the `mntr` four-letter word (`4lw`) command (which must be whitelisted in ZooKeeper's `4lw.commands.whitelist`):

- **`endpoint`**: Defaults to `localhost:2181` (`host:port`).
- **`timeout`**: Defaults to `10s`.
- **`initial_delay`**: Defaults to `1s`.

## 2. Resource Attributes and Operational Caveats

- **Resource Attributes**: Cluster/server metadata such as `zk.version` and `server.state` (e.g., `standalone`) are emitted as OpenTelemetry resource attributes rather than metric names, while collected ZooKeeper metrics are enabled by default.
- **ZooKeeper 3.6+ New Metric System Caveat**: When ZooKeeper's `metricsProvider.className=org.apache.zookeeper.metrics.prometheus.PrometheusMetricsProvider` is enabled in `zoo.cfg`, `mntr` emits quantile-labeled lines (e.g., `zk_propagation_latency{quantile="0.5"}	NaN`) that fail `zookeeperreceiver`'s legacy line parser (tracked in `#20702`), so operators using `PrometheusMetricsProvider` should scrape ZooKeeper's Prometheus endpoint directly instead.

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the OpenTelemetry Collector Contrib URLs resolve.
