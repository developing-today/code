# Research Supplement: OpenTelemetry Collector purefbreceiver

- Story: `developing-today/code #21513` (Refs #21513, Refs #18437, Refs #20785)
- Batch / Track / Cells: `21513-b425` / Track G / `G562-G564`
- Primary Source: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/purefbreceiver
- Ecosystem Explorer: https://explorer.opentelemetry.io/collector/components/contrib/purefbreceiver?type=receiver&version=0.160.0

## Overview

`purefbreceiver` in `opentelemetry-collector-contrib` (alpha stability, metrics
signal) scrapes metrics from Pure Storage FlashBlade systems via the Pure
Storage FlashBlade OpenMetrics Exporter. It exposes a standard Collector
factory (`NewFactory() receiver.Factory`) and `Config` struct with
`Validate() error` and squashed `confighttp.ClientConfig`.

## Configuration Structure and Reload Intervals

The Go package API defines three top-level configuration types:

- `Config`: embeds `confighttp.ClientConfig` (`mapstructure:",squash"`),
  `Settings *Settings`, and scraper target slices (`Arrays`, `Clients`, etc.),
  with `endpoint` required to point to the FlashBlade OpenMetrics exporter URL.
- `Settings`: wraps `ReloadIntervals *ReloadIntervals` (`reload_intervals`).
- `ReloadIntervals`: configures independent `time.Duration` intervals for
  three FlashBlade scraper domains:
  - `array` (`Array time.Duration`): array-level FlashBlade metrics.
  - `clients` (`Clients time.Duration`): client I/O and activity metrics.
  - `usage` (`Usage time.Duration`): storage capacity and usage metrics.

## Spec-Gen Takeaways

- Keep `purefbreceiver`'s three-domain reload model (`array`, `clients`,
  `usage`) distinct from `purefareceiver`'s five-domain FlashArray model when
  generating configuration schema and validation tests.
- Validate `confighttp.ClientConfig` endpoint presence and positive duration
  bounds on `reload_intervals` inside `Config.Validate()` unit tests.
