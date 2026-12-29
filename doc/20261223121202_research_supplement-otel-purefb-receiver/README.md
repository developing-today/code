# OpenTelemetry Collector `purefbreceiver` (Pure Storage FlashBlade Receiver)

- **Track**: Track G (`G772-G774`)
- **Batch**: `21513-b583` (`code-producer-seat`)
- **Primary Sources**:
  - Go Package Reference: `github.com/open-telemetry/opentelemetry-collector-contrib/receiver/purefbreceiver` (`https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/purefbreceiver`)
  - OpenTelemetry Ecosystem Explorer: _Pure Storage FlashBlade Receiver_ (`https://v1--otel-ecosystem-explorer.netlify.app/collector/components/contrib/purefbreceiver?version=0.161.0`)

## 1. Component Role and Pipeline Architecture

The `purefbreceiver` component in `opentelemetry-collector-contrib` ingests metrics from Pure Storage FlashBlade systems by scraping the **Pure Storage FlashBlade OpenMetrics Exporter** (`PureStorage-OpenConnect/pure-fb-openmetrics-exporter`).

- **Signal and Stability**: Metrics (`alpha` stability, Apache-2.0 license, shipped in `opentelemetry-collector-contrib`).
- **Explicit Opt-In Scraping**: Only scraper endpoints explicitly configured in the Collector YAML (such as `arrays`, `clients`, `usage`) are scraped -- unconfigured endpoints are not polled automatically.

## 2. Go Configuration Schema (`Config`, `Settings`, `ReloadIntervals`)

From `receiver/purefbreceiver` (`config.go`):

- **`Config`**:
  - Embeds `confighttp.ClientConfig` (`mapstructure:",squash"`), including the required `endpoint` URL (documented example/default: `http://172.31.60.207:9491/metrics/array`).
  - `Settings *Settings` (`mapstructure:"settings"`): per-scraper reload interval settings.
  - `Arrays []internal.ScraperConfig` (`mapstructure:"arrays"`): list of FlashBlade arrays to query.
  - `Clients` (and usage scraper configs): explicit scraper target lists.
  - Exposes `func (c *Config) Validate() error` and `func NewFactory() receiver.Factory`.
- **`Settings` / `ReloadIntervals`**:
  - `ReloadIntervals` struct defines `time.Duration` reload intervals per scraper family:
    - `Array` (`mapstructure:"array"`)
    - `Clients` (`mapstructure:"clients"`)
    - `Usage` (`mapstructure:"usage"`)

## 3. Spec-Gen Invariants and Validation Checklist

- **Explicit Endpoint Override**: Always override `endpoint` with the environment's actual FlashBlade OpenMetrics Exporter URL rather than leaving the example private IP in place.
- **Per-Scraper Configuration**: Explicitly configure each required scraper list (`arrays`, `clients`, etc.) and align `settings.reload_intervals` (`array`, `clients`, `usage`) with exporter refresh cadence to avoid redundant scrapes.
- **Credential Hygiene**: Pass FlashBlade exporter authentication tokens via environment variables or secret managers rather than plaintext Collector YAML.
