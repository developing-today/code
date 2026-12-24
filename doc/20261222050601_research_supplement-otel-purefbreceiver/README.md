# Research Supplement: OpenTelemetry Collector Contrib `purefbreceiver`

- **Story**: developing-today/code #21513 (Refs #18437, #20785)
- **Track / Cells**: Track G (`G694-G696`)
- **Batch**: `21513-b524` (`code-producer-seat`)
- **Canonical Sources**:
  - OpenTelemetry Collector Contrib (`receiver/purefbreceiver`): https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/purefbreceiver
  - Pure Storage FlashBlade OpenMetrics Exporter reference: https://github.com/PureStorage-OpenConnect/pure-fb-openmetrics-exporter

## Overview

The `purefbreceiver` component in OpenTelemetry Collector Contrib collects telemetry from **Pure Storage FlashBlade** scale-out file and object storage systems by orchestrating OpenMetrics/Prometheus scrapes against the Pure FlashBlade OpenMetrics exporter. It converts array-level, client-level, usage, and bucket/filesystem metrics into OpenTelemetry metric streams.

## Configuration and Scraping Architecture

1. **Category-Scoped Scrape Jobs**: Operators configure an exporter `endpoint` and independent scrape blocks (`array`, `clients`, `usage`) with per-group `reload_interval` and `scrape_interval` controls so high-cardinality per-client NFS/S3 statistics can be sampled less aggressively than array health and throughput counters.
2. **Authenticator Extensions**: Uses OpenTelemetry collector `auth` extensions (typically `bearertokenauth`) bound per FlashBlade array entry, avoiding hardcoded tokens in scrape parameters and supporting credential rotation.
3. **HTTP/TLS Client Configuration**: Embeds standard OpenTelemetry `confighttp` client settings for TLS verification, custom CA certificates, and request timeouts across management VLANs.

## Operational Considerations

- **Client Cardinality**: FlashBlade clusters serving large Kubernetes or HPC fleets can expose thousands of distinct NFS/S3 client endpoints; bounding `clients` scrape frequency and applying collector `filter` or `metricstransform` processors prevents downstream TSDB cardinality spikes.
- **Exporter Prerequisite**: Like `purefareceiver`, `purefbreceiver` relies on the Pure FlashBlade OpenMetrics exporter rather than querying the FlashBlade REST API directly.
