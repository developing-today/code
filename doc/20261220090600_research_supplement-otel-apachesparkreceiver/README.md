# Research Supplement: OpenTelemetry Collector `apachesparkreceiver`

- **Batch**: `21513-b436` (`code-producer-seat`)
- **Track / Cells**: Track G (`G577-G579`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/apachesparkreceiver

## 1. Purpose and Scope

`apachesparkreceiver` (component type `apache_spark`, with deprecated alias `apachespark`) is an OpenTelemetry Collector Contrib metrics receiver (`alpha: metrics`) that monitors Apache Spark clusters and running applications by polling the Spark REST API.

## 2. Scraped Spark REST Endpoints

The receiver collects memory utilization, CPU utilization, shuffle operations, garbage collection time, and I/O metrics from four Spark REST API endpoints:

- `/metrics/json`
- `/api/v1/applications/[app-id]/stages`
- `/api/v1/applications/[app-id]/executors`
- `/api/v1/applications/[app-id]/jobs`

## 3. Key Configuration Parameters

Per `Config` in `pkg.go.dev`:

| Setting               | Default                 | Purpose                                                                                                               |
| --------------------- | ----------------------- | --------------------------------------------------------------------------------------------------------------------- |
| `endpoint`            | `http://localhost:4040` | Apache Spark Web UI / REST endpoint (`[http][://]{host}[:{port}]`).                                                   |
| `collection_interval` | `60s`                   | Scrape cadence parsed via Go `time.ParseDuration`.                                                                    |
| `initial_delay`       | `1s`                    | Delay before the first scrape cycle after Collector startup.                                                          |
| `application_names`   | _(empty -- all apps)_   | Optional allowlist of Spark application names to monitor; when omitted, all applications at the endpoint are scraped. |

The configuration embeds `scraperhelper.ControllerConfig`, `metadata.MetricsBuilderConfig`, and `confighttp.ClientConfig` (enabling TLS, headers, and auth extensions).

## 4. Operational Notes

- **Component Naming**: Prefer `apache_spark` in Collector YAML configs; `apachespark` remains accepted as a deprecated alias that logs a warning.
- **Endpoint Scope**: Because Spark's default port `4040` serves a single driver UI (and increments to `4041`, `4042`, ... for concurrent drivers on the same host), multi-application deployments should target the Spark History Server or configure per-driver endpoints.

## 5. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm `pkg.go.dev` URL resolves and verify REST endpoints and config defaults.
