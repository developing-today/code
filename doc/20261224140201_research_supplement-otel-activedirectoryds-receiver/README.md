# Research Supplement: OpenTelemetry Collector `activedirectorydsreceiver`

- **Track / Cells**: Track G (`G838-G840`)
- **Batch**: `21513-b635` (`code-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/activedirectorydsreceiver

## Overview

The OpenTelemetry Collector Contrib `activedirectorydsreceiver` (Active Directory Domain Services Receiver, component `active_directory_ds`) collects operational metrics from an Active Directory domain controller via Windows Performance Counters. Its stability level is `beta` for metrics (Apache-2.0 licensed, tested in `opentelemetry-collector-contrib` v0.167.0).

## Configuration Model

The Go `Config` struct composes two squashed sub-configurations:

- `scraperhelper.ControllerConfig`: controls scraping cadence via `collection_interval` (default `10s`) and startup wait via `initial_delay` (default `1s`).
- `metadata.MetricsBuilderConfig`: exposes the `metrics` map (`DefaultMetricsSettings`) to enable or disable individual AD DS metrics defined in `metadata.yaml`.

## Platform Architecture

- The package separates platform-specific wiring across `factory.go` (Windows performance counter scraper) and `factory_others.go` (non-Windows build stub) so cross-platform Collector distributions compile cleanly while only activating Windows Performance Counter collection on Windows hosts.
- All configuration parameters are optional; omitting them uses `DefaultMetricsSettings`, `collection_interval: 10s`, and `initial_delay: 1s`.
