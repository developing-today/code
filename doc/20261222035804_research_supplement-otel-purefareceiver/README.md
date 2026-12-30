# Research Supplement: OpenTelemetry Collector Contrib purefareceiver

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track G (`G691-G693`)
- **Batch**: `21513-b521` (`offset-producer-seat`)
- **Canonical Sources**:
  - OpenTelemetry Collector Contrib (`receiver/purefareceiver`): https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/purefareceiver
  - Pure Storage FlashArray OpenMetrics Exporter reference: https://github.com/PureStorage-OpenConnect/pure-fa-openmetrics-exporter

## Overview

The `purefareceiver` component in OpenTelemetry Collector Contrib scrapes telemetry from **Pure Storage FlashArray** systems by wrapping and scheduling OpenMetrics/Prometheus scrapes against the Pure FlashArray OpenMetrics exporter endpoints. It translates array, host, pod, volume, and directory metrics into OpenTelemetry metric data points with consistent resource attribution.

## Configuration and Scraping Model

1. **Multi-Endpoint Scrape Groups**: Configuration defines a target `endpoint` (the Pure FlashArray OpenMetrics exporter base URL) plus per-category scrape blocks (`array`, `hosts`, `volumes`, `pods`, `directories`) so operators can assign distinct `reload_interval` / scrape intervals to high-cardinality volume metrics versus low-cardinality array health metrics.
2. **Authentication Integration**: Supports OpenTelemetry `auth` extensions (such as `bearertokenauth`) referenced per array entry via `auth.authenticator`, keeping API tokens out of static scrape URLs and allowing centralized token rotation.
3. **TLS and HTTP Client Settings**: Inherits standard OpenTelemetry `confighttp` client settings (`tls.insecure_skip_verify`, custom CA bundles, timeouts) for connecting to on-premises storage management networks.

## Operational and Cardinality Notes

- **Cardinality Control**: FlashArray deployments with thousands of volumes or snapshots can generate large Prometheus scrape payloads; staggering `volumes` and `hosts` scrape intervals independently from `array` metrics prevents collector memory spikes.
- **Exporter Dependency**: `purefareceiver` does not query the proprietary FlashArray REST API directly; it requires the Pure FlashArray OpenMetrics exporter to be reachable and authorized with a read-only FlashArray API token.
