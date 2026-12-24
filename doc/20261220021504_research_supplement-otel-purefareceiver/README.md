# Research Supplement: OpenTelemetry Collector purefareceiver

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b422` / Track G / `G559-G561`
- Primary Source: https://otel.fyi/components/receiver/purefareceiver
- Reference Issue: https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/37754

## Overview

`purefareceiver` in `opentelemetry-collector-contrib` scrapes telemetry from
Pure Storage FlashArray systems via the FlashArray API and emits OpenTelemetry
metrics. Its factory and receiver lifecycle follow the standard Collector
`metricsReceiver` pattern (`NewFactory`, `Start`, `Shutdown`) shared with
sibling storage receivers such as `purefbreceiver`.

## Scraper Domains and Reload Intervals

The receiver organizes FlashArray telemetry collection across five distinct
scraper domains with independently configurable reload intervals under
`settings.reload_intervals`:

- `array` (e.g., `10s`): array-level capacity, latency, and throughput metrics
- `hosts` (e.g., `13s`): connected host I/O and performance metrics
- `directories` (e.g., `15s`): directory-level storage metrics
- `volumes` (e.g., `25s`): volume performance and space utilization metrics
- `pods` (e.g., `30s`): Pure Storage pod-level replication and I/O metrics

Staggering reload intervals across domains avoids synchronized API bursts
against the FlashArray management endpoint.

## Configuration Validation Notes

- Required fields include the FlashArray target `endpoint` and array
  authentication configuration; Collector issue `#37754` highlighted the need
  for explicit `Validate()` enforcement when `endpoint` is omitted so
  misconfigurations fail fast at startup rather than at scrape time.
- Exported Go API surface adheres to `checkapi` rules (exposing `NewFactory`
  rather than extra top-level constructors).

## Spec-Gen Takeaways

- Validate required `endpoint` and non-negative/positive per-domain
  `reload_intervals` (`array`, `hosts`, `directories`, `volumes`, `pods`) in
  configuration schema tests.
- Keep each scraper domain independently schedulable and fault-isolated so an
  error in one FlashArray API endpoint does not stall metrics from the other
  four domains.
