# Research Supplement: OpenTelemetry Collector Contrib `postgresqlreceiver` (G496-G498)

- **Story**: `Refs #21513` (`Refs #18437`, `Refs #20785`)
- **Batch / Cells**: `21513-b375` / `G496-G498` (Track G)
- **Primary Sources**:
  - OpenTelemetry Collector Contrib, `receiver/postgresqlreceiver/README.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/postgresqlreceiver/README.md
  - OpenTelemetry Collector Contrib, `receiver/postgresqlreceiver/documentation.md`: https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/postgresqlreceiver/documentation.md

## 1. Purpose and Connection Architecture

`postgresqlreceiver` scrapes metrics and query-level telemetry events from PostgreSQL instances over either TCP or Unix domain sockets:

- **`endpoint` and `transport`**: Defaults to `endpoint: localhost:5432` and `transport: tcp`. When `transport: unix` is configured, `host:port` is translated internally to `/host.s.PGSQL.port`.
- **Connection Pooling**: Exposes `connection_pool` controls (`max_idle_time`, `max_lifetime`, `max_idle`, `max_open`) to bound monitoring overhead on the database server.
- **`connect_database` vs. `databases`**: `connect_database` (default `postgres`) is used for database discovery and cluster-wide queries including `pg_stat_statements`. `databases` (default `[]`, meaning all non-template databases) scopes per-database metric collection only; query sample and top query collectors ignore `databases` and filter solely via `exclude_databases`.
- **Exclusion Filters**: `exclude_databases` prevents per-database connections and filters queries (except `connect_database`, which is always connected for discovery). `exclude_users` filters noisy service or monitoring accounts out of query samples and top queries so they do not consume `max_rows_per_query`, `top_n_query`, or `EXPLAIN` budgets.

## 2. Metrics, Roles, and Telemetry Events

### 2.1 Backend Metrics and `pg_monitor` Role

Default metrics such as `postgresql.backends` count all backend processes per database (including non-client backends like autovacuum and parallel workers) with attributes:

- `postgresql.backend.type` (e.g., `client backend`, `autovacuum worker`, `parallel worker`, `walsender`, `logical replication worker`).
- `postgresql.backend.state` (opt-in: `active`, `idle`, `idle in transaction`).
- `postgresql.backend.wait_event.type` (opt-in: `Lock`, `IO`, or `none`).

When the monitoring user lacks the `pg_monitor` role, unavailable fields degrade to `"unknown"`.

### 2.2 Query Samples, Trace Correlation, and Top Queries

- **`db.server.query_sample`**: If a valid W3C `traceparent` is observed in `application_name` or inside a `/* */` SQL comment of a sampled query, the receiver populates trace ID and span ID on the emitted log record for end-to-end trace correlation.
- **`db.server.top_query`**: Collects top query statistics on a configurable Go duration interval (falling back to global `collection_interval`) using `pg_stat_statements` installed in `connect_database`.
- **Vector Search Metrics**: Supports vector search/insert telemetry (`vector.search.calls`, `vector.search.duration`, `vector.search.rows_returned`, `postgresql.vector.insert.rows`, `postgresql.vector.insert.duration`) when applicable.

## 3. Resource Model Feature Gate (`useOTelSemconv`)

- **Disabled (default, legacy per-entity model)**: Emits separate resources per database, table, and index with `postgresql.database.name`, `postgresql.table.name`, `postgresql.index.name`, and `postgresql.schema.name` as resource attributes, and `service.instance.id` in `host:port` format.
- **Enabled (alpha, OTel semantic conventions)**: Emits a single resource per server with UUID v5 `service.instance.id` and moves `db.namespace` (`{database}` / `{schema}`), `db.collection.name`, and `postgresql.index.name` to metric-level attributes.

## 4. Architecture and Verification Notes

- Grant the dedicated collector user `pg_monitor` and list it in `exclude_users` so self-monitoring traffic does not skew query samples.
- Pin `connect_database` explicitly when `pg_stat_statements` is installed outside `postgres`.
- Plan dashboard and alert migrations carefully before enabling `useOTelSemconv`, as resource-to-metric attribute shifts change series identity.
