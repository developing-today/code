# Research Supplement: OpenTelemetry Collector `mysqlreceiver` (G502-G504)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b380` / `G502-G504` (Track G)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib, `receiver/mysqlreceiver/README.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/mysqlreceiver/README.md
  - OpenTelemetry Collector Contrib, `receiver/mysqlreceiver/documentation.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/mysqlreceiver/documentation.md

## 1. Scraping Scope and Core Configuration

`mysqlreceiver` queries MySQL global status counters and InnoDB tables on a configurable scrape schedule (`collection_interval`, default `10s`; `initial_delay`, default `1s`):

- **Connection & Transport**: Defaults to `endpoint: localhost:3306` over `transport: tcp` with `username: root` and `allow_native_passwords: true`. When `database` is omitted, metrics are collected across all databases.
- **TLS & IAM Auth**: If `tls` is omitted, TLS is disabled by default; setting `tls.insecure: false` enables verified TLS (with optional `server_name_override`). For RDS MySQL / Aurora MySQL, `db_auth` references a `dbauth` provider extension (such as `aws_iam_db_auth`), is mutually exclusive with static `password`, requires TLS (`tls.insecure: false`), and automatically enables `mysql_clear_password` for IAM tokens over TLS.
- **Resource Attributes**: The receiver emits `server.address` and `server.port` resource attributes identifying the monitored MySQL instance.

## 2. Statement Events and Query Sample Collection

Beyond baseline global/InnoDB metrics, `mysqlreceiver` supports statement-level telemetry with explicit cardinality bounds:

- **`statement_events`**: Controls `mysql.statement_events.count` and `mysql.statement_events.wait.time` via `digest_text_limit` (default `120` chars), `time_limit` (default `24h`), and `limit` (default `250` records).
- **`query_sample_collection`**: Controls `db.server.query_sample` events via `max_rows_per_query` (default `100` rows per scrape).
- **Version Caveat**: Top-query `EXPLAIN` plan collection depends on `query_sample_text`; MariaDB and MySQL 5.x lack `query_sample_text`, so query plans are unavailable on those servers.

## 3. Architecture and Verification Notes

- When scraping multi-node MySQL clusters with multiple `mysql/<node>` receiver instances, verify that downstream exporters preserve `server.address` and `server.port` (for example, via `resource_to_telemetry_conversion` on Prometheus exporters) so identical metric names from different nodes do not collide.
- Keep `statement_events.limit` and `digest_text_limit` explicitly bounded in production to prevent high-cardinality metric explosions from ad-hoc SQL queries.
