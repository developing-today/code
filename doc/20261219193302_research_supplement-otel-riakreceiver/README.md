# Research Supplement: OpenTelemetry Collector Contrib `riakreceiver`

- **Track / Cells**: Track G (`G541-G543`)
- **Batch**: `21513-b409` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [OpenTelemetry Collector Contrib `receiver/riakreceiver` README](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/riakreceiver/README.md)
  - [Go Package Documentation: `receiver/riakreceiver`](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/riakreceiver)

## Overview

The `riakreceiver` component in `opentelemetry-collector-contrib` is a metrics-only OpenTelemetry Collector receiver that scrapes operational telemetry from a Riak node via its HTTP `/stats` endpoint.

## Configuration Surface

- **`endpoint`** (default: `http://localhost:8098`): Base HTTP URL of the Riak node to monitor; the receiver queries the node's `/stats` endpoint.
- **`collection_interval`** (default: `60s`): Polling cadence at which the receiver scrapes `/stats` and emits OpenTelemetry metrics.
- **Supported Telemetry**: Metrics only (emits node-scoped metrics associated with `riak.node` resource attributes).

## Operational and Specification Takeaways

1. **Pull-Based HTTP Telemetry**: Scraping a single JSON `/stats` endpoint on a configurable `collection_interval` cleanly decouples collector health from Riak node write paths.
2. **Resource Attribution**: Modeling each scraped instance under `riak.node` allows multi-node Riak clusters to be monitored either via sidecar collectors (`localhost:8098`) or centralized collectors targeting per-node endpoints.
3. **Default Cadence Alignment**: A `60s` default scrape interval balances cardinality and network overhead for distributed key-value store telemetry while remaining tunable per deployment.
