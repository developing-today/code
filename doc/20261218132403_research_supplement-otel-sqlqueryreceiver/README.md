# Research Supplement: OpenTelemetry Collector `sqlqueryreceiver`

- **Batch**: `21513-b348` (`code-producer-seat`)
- **Track / Cells**: Track G (`G460`-`G462`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: OpenTelemetry Collector Contrib, _SQL Query Receiver (`sqlqueryreceiver`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/sqlqueryreceiver

## 1. Architecture, Drivers, and Dual-Signal Extraction (G460)

The OpenTelemetry Collector `sqlqueryreceiver` periodically executes user-configured SQL queries against relational databases and converts result rows into OTLP **metrics** and/or **logs**.

- **Supported Drivers**: Built-in Go `database/sql` drivers include `postgres`, `mysql`, `sqlserver`, `oracle`, `snowflake`, `clickhouse`, `hdb` (SAP HANA), and `db2` (platform-dependent).
- **Connection Configuration**:
  - `driver`: Database driver identifier.
  - `datasource`: Driver-specific DSN / connection string (credentials should be injected via environment variable expansion `${env:DB_DSN}` rather than hardcoded).
  - `collection_interval`: Scraper polling cadence (inherited from `scraperhelper.ControllerConfig`, default `10s` or configured interval).
  - `storage`: Optional ID of a configured `storage` extension (such as `file_storage`) used to persist incremental tracking watermarks across Collector restarts.

## 2. Metric and Log Mapping Schema (G461)

Each entry under `queries:` defines a `sql:` statement plus `metrics:` and/or `logs:` mappings:

### Metric Extraction (`queries[*].metrics`)

- `metric_name`: Emitted OTel metric name.
- `value_column`: Result column name containing the numeric observation.
- `attribute_columns`: Optional list of result column names attached as datapoint attributes.
- `data_type`: `gauge` (default) or `sum`.
- `value_type`: `int` or `double` (parsed from column values).
- `aggregation`: `cumulative` (default) or `delta` (for `sum`).
- `monotonic`: `true` or `false` (for `sum`).
- `unit`, `description`, `static_attributes`: Metadata and constant labels applied to emitted datapoints.

### Incremental Log Extraction (`queries[*].logs`)

- `body_column`: Result column mapped to the OTLP log record body.
- `attribute_columns`: Columns mapped to log record attributes.
- `id_column` / `tracking_column` & `tracking_start_value`: Enables **cursor-based incremental polling** so the receiver only ingests rows newer than the last seen watermark (bound into the SQL query as a positional/named parameter such as `?` or `$1`, e.g., `WHERE id > $1 ORDER BY id ASC`).
- When `storage` is configured, the receiver checkpoints the latest `tracking_column` value to disk after each successful scrape, preventing duplicate log ingestion across restarts.

## 3. Operational Guardrails and Spec-Gen Invariants (G462)

- **Read-Only Query Discipline**: The receiver executes arbitrary SQL strings from config; production deployments must bind `datasource` to a least-privilege read-only database role with statement timeouts to prevent heavy scans from degrading OLTP workloads.
- **Missing or NULL Column Behavior**: A missing `value_column` or unparseable non-numeric string in a metric query fails row extraction and records a scrape error; `COALESCE(...)` should be used in SQL when nullable aggregates (`SUM`, `AVG`) may return `NULL`.
- **Config & Runtime Test Targets**:
  1. Verify `queries[*]` without either `metrics` or `logs` (or with empty `sql`) fails receiver config validation.
  2. Verify `data_type: sum` enforces valid `aggregation` (`cumulative`/`delta`) and `monotonic` settings.
  3. Verify `tracking_column` advances strictly monotonically across scrapes and persists via the `storage` extension across restarts.
  4. Verify `attribute_columns` and `static_attributes` attach cleanly to emitted datapoints without clobbering `value_column`.
- **Primary Source**: OpenTelemetry Collector Contrib, _SQL Query Receiver (`sqlqueryreceiver`)_ -- https://github.com/open-telemetry/opentelemetry-collector-contrib/tree/main/receiver/sqlqueryreceiver
