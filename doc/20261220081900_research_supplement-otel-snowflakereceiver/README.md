# Research Supplement: OpenTelemetry Collector `snowflakereceiver`

- **Batch**: `21513-b434` (`code-producer-seat`)
- **Track / Cells**: Track G (`G574-G576`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/snowflakereceiver/documentation.md
  - https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib

## 1. Purpose and Scope

`snowflakereceiver` is an OpenTelemetry Collector Contrib metrics receiver (`github.com/open-telemetry/opentelemetry-collector-contrib/receiver/snowflakereceiver`) that scrapes operational, query, and storage telemetry from a Snowflake account and emits OpenTelemetry metrics.

## 2. Default Metrics and Attributes

Per the component's `documentation.md`, default metrics (each toggleable via `metrics.<metric_name>.enabled: false`) include:

| Metric Name                          | Type / Value     | Unit | Scope                                              |
| ------------------------------------ | ---------------- | ---- | -------------------------------------------------- |
| `snowflake.database.query.count`     | Gauge (`Int`)    | `1`  | Query volume per database/schema/warehouse.        |
| `snowflake.query.executed`           | Gauge (`Double`) | `1`  | Executed query counts across statuses.             |
| `snowflake.query.execution_time.avg` | Gauge (`Double`) | `s`  | Average query execution duration.                  |
| `snowflake.query.bytes_written.avg`  | Gauge (`Double`) | `By` | Average bytes written per query.                   |
| `snowflake.query.bytes_deleted.avg`  | Gauge (`Double`) | `By` | Average bytes deleted per query.                   |
| `snowflake.query.queued_provision`   | Gauge (`Double`) | `1`  | Queries queued waiting on warehouse provisioning.  |
| `snowflake.queued_overload_time.avg` | Gauge (`Double`) | `s`  | Average queue wait time due to warehouse overload. |

Common recommended attributes emitted on query metrics include `database_name` (default `snowflake`), `schema_name`, `warehouse_name`, `warehouse_size`, `query_type`, `execution_status`, and `error_message` (when present).

## 3. Operational and Engineering Notes

- **Pre-Scrape Metric Gating**: Recent contrib maintenance added pre-scrape checks to skip Snowflake queries when corresponding metrics are disabled, reducing unnecessary Snowflake warehouse compute/credits consumption.
- **Cardinality Management**: Because `error_message` and `schema_name` can produce high-cardinality series in multi-tenant Snowflake accounts, deployments should review attribute filtering or metric toggles when scraping busy warehouses.
- **Stability**: Metrics emitted by `snowflakereceiver` are marked `Development` / `alpha` in Collector Contrib metadata, so metric names and attribute sets may evolve across Collector releases.

## 4. Verification and Handoff Notes

- Additive docs-only supplement (`compiled_by_producer: false`).
- Integrator verification: confirm primary source URLs resolve and check metric names against current `receiver/snowflakereceiver/documentation.md`.
