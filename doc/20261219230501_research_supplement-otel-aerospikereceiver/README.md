# Research Supplement: OpenTelemetry Collector Contrib -- Aerospike Receiver (`aerospikereceiver`) (G550-G552)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track G (`G550-G552`)
- **Primary Sources**:
  - [Aerospike Receiver - OpenTelemetry Collector Explorer](https://explorer.opentelemetry.io/collector/components/contrib/aerospikereceiver?type=receiver&version=0.160.0)
  - [OpenTelemetry Collector Receivers](https://opentelemetry.io/docs/collector/components/receiver/)

## Overview

The OpenTelemetry Collector Contrib Aerospike Receiver (`aerospikereceiver`, stability: Alpha) is a metrics receiver designed to scrape performance and health metrics from one or more Aerospike database nodes. It plugs into standard Collector metrics pipelines (`receivers: aerospike:`) alongside batch processors and OTLP exporters.

## Configuration and Pipeline Integration

1. **Endpoint and Scrape Controls**:
   - Connects to Aerospike node endpoints (default service port `3000`, for example `endpoint: "localhost:3000"`).
   - Supports top-level receiver configuration controls including `endpoint` and `collection_interval` (as tracked in `opentelemetry-collector-contrib` CHANGELOG #48276) so operators can bound scrape cadence across clustered nodes.
2. **Distributed Store Observability**:
   - Enables centralized monitoring of low-latency, clustered Aerospike nodes by forwarding scraped database metrics through standard Collector batching and OTLP export pipelines without embedding vendor-specific exporters into application services.

## Relevance to `developing-today/code`

- **Decoupled Scraper Boundary**: Collecting node metrics out-of-band via a thin scraper with explicit `endpoint` and `collection_interval` parameters avoids coupling storage-engine hot paths to downstream telemetry exporters.
- **Alpha Stability Signaling**: Explicitly labeling receiver stability (`alpha`) in component registries sets clear expectations around schema and config evolution.

## References

- OpenTelemetry Collector Explorer, "Aerospike Receiver": https://explorer.opentelemetry.io/collector/components/contrib/aerospikereceiver?type=receiver&version=0.160.0
- OpenTelemetry Documentation, "Receivers": https://opentelemetry.io/docs/collector/components/receiver/
