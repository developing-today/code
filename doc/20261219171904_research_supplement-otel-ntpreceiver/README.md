# Research Supplement: OpenTelemetry Collector Contrib `ntpreceiver` (G535-G537)

- **Batch**: `21513-b404` (`code-producer-seat`)
- **Track**: Track G (`G535-G537`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `1a0ef4cf9e5806a8b304f5fe70394748fee3ec82`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `ntpreceiver` README: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/ntpreceiver/README.md
  - OpenTelemetry Collector Contrib `ntpreceiver/metadata.yaml`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/ntpreceiver/metadata.yaml
  - OpenTelemetry Collector Component Explorer (`ntpreceiver`): https://explorer.opentelemetry.io/collector/components/contrib/ntpreceiver

## 1. Component Overview

The **NTP Receiver (`ntpreceiver`)** in `opentelemetry-collector-contrib` periodically queries a configured Network Time Protocol (NTP) server and emits local-to-server clock-offset telemetry into a Collector metrics pipeline. Its documented component stability level is **beta** for the **metrics** signal.

## 2. Configuration Surface

Key YAML settings documented in `receiver/ntpreceiver/README.md`:

- `endpoint` (default `pool.ntp.org:123`): target NTP server address formatted as `{host}:{port}`.
- `collection_interval` (default `30m`): scrape cadence parsed via Go's `time.ParseDuration` (supporting `ns`, `us`, `ms`, `s`, `m`, `h`). The 30-minute default avoids unnecessary polling load on public NTP pools while still detecting host clock drift.
- `initial_delay` (default `1s`): startup delay before the first NTP scrape runs.
- `metrics`: per-metric enable/disable controls backed by generated `DefaultMetricsSettings`.

## 3. Emitted Telemetry (`metadata.yaml`)

- **Metric**: `ntp.offset`
  - **Description**: Time difference between local and NTP server clocks.
  - **Unit**: `ns` (nanoseconds).
  - **Instrument**: Gauge.
- **Resource Attribute**: `ntp.host` (identifies the queried NTP server host; note that upstream issue `#43129` tracked population behavior of `ntp.host` in `ResourceAttributes` across versions, so consumers should verify attribute presence in their target Collector release).

## 4. Relevance to `developing-today/code`

- **Distributed Clock-Skew Observability**: Local-first sync engines, lease/timeout managers, and distributed logs rely on bounded host clock skew. Scraping `ntp.offset` in nanoseconds via a low-frequency (`30m`) Collector receiver gives a lightweight, standard OTLP signal for alerting on host clock drift before timestamp-ordered operations degrade.
- **Schema-Driven Metric Governance**: `ntpreceiver` exemplifies OpenTelemetry Collector Contrib's `metadata.yaml` pattern, where metric names, units, instrument kinds, and resource attributes are declared declaratively alongside receiver configuration.
