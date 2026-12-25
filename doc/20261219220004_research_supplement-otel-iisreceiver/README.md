# Research Supplement: OpenTelemetry Collector Contrib -- Microsoft IIS Receiver (`iisreceiver`) (G547-G549)

- **Programme**: `developing-today/code` Spec-Gen Producer Programme (`Refs #21513`, `Refs #18437`, `Refs #20785`)
- **Track / Cells**: Track G (`G547-G549`)
- **Primary Source**: [Microsoft IIS Receiver - opentelemetry-collector-contrib](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/iisreceiver/README.md)

## Overview

The OpenTelemetry Collector Contrib Microsoft IIS Receiver (`iisreceiver`) scrapes metrics from a Microsoft Internet Information Services (IIS) instance by querying Windows Performance Counters. Because it relies directly on Windows Performance Counters, `iisreceiver` is strictly a Windows-only receiver.

## Configuration and Metric Scope

1. **Scraper Timing Controls**:
   - `collection_interval` (optional, default `10s`): Controls the cadence at which the receiver emits scraped IIS metrics into the collector pipeline.
   - `initial_delay` (optional, default `1s`): Defines how long the receiver waits before executing its first scrape after collector startup, preventing burst contention during host or service initialization.
   - Full receiver settings are defined in `config.go`, with minimal pipeline activation via `receivers: iis:`.
2. **Application Pool Telemetry**:
   - Emits IIS performance metrics documented in `documentation.md`, including IIS Application Pool state and uptime metrics added to track worker pool availability and lifecycle restarts (tracked in `opentelemetry-collector-contrib` PR #34924).
3. **Platform-Scoped Collector Design**:
   - Isolating OS-native counter collection behind a dedicated platform-specific receiver keeps cross-platform collector distributions clean while preserving zero-agent overhead on Windows hosts.

## Relevance to `developing-today/code`

- **Bounded Telemetry Intervals**: Exposing explicit `collection_interval` and `initial_delay` knobs with conservative defaults (`10s` / `1s`) provides a clean blueprint for host metrics scrapers that must avoid startup thundering herds.
- **OS-Scoped Adapters**: Explicitly marking OS-coupled adapters (such as Windows Performance Counter readers) at the component boundary keeps core portable crates free of conditional platform leakage.

## References

- OpenTelemetry Collector Contrib, "Microsoft IIS Receiver": https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/iisreceiver/README.md
- OpenTelemetry Collector Contrib CHANGELOG (PR #34924): https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md
