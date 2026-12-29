# Research Supplement: OpenTelemetry Collector Contrib -- `bigipreceiver`

- **Batch / Seat**: `21513-b454` (`code-producer-seat`)
- **Cells**: `G601-G603` (Track G -- OpenTelemetry Collector Receivers)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: [opentelemetry-collector-contrib bigipreceiver](https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/bigipreceiver) (see also [opentelemetry-collector-contrib CHANGELOG](https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md))

## 1. Scope & Collection Mechanism

`bigipreceiver` is a metrics receiver (`otelcol/bigipreceiver`) in `opentelemetry-collector-contrib` that scrapes operational telemetry from F5 BIG-IP load-balancing appliances via the F5 iControl REST API:

- **Signal Coverage**: Metrics only (virtual server, pool, pool member, and node health/traffic counters exposed over iControl REST endpoints).
- **Scraper Lifecycle**: Follows the OpenTelemetry Collector Contrib scraper-controller pattern, polling configured BIG-IP management endpoints on a fixed `collection_interval` and emitting normalized OpenTelemetry metric datapoints.

## 2. Maintenance Lifecycle & Operational Considerations

- In OpenTelemetry Collector Contrib component stability tracking, `bigipreceiver` has been flagged with `"unmaintained": ["metrics"]` in contrib weekly status reports when lacking active codeowners.
- Operators deploying contrib receivers against network appliances should isolate management-plane credentials, enforce TLS verification on the iControl REST endpoint, and monitor component maintenance status before upgrading collector distributions.

## 3. Engineering Takeaways for `developing-today/code`

- Track **explicit component stability and maintenance status** (`beta`, `unmaintained`) in machine-readable metadata so downstream distributions surface ownership gaps automatically.
- Keep appliance-polling collectors decoupled from core pipelines via bounded scrape intervals and isolated read-only API credentials.
