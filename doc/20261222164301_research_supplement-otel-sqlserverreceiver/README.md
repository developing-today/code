# Research Supplement: OpenTelemetry Collector `sqlserverreceiver`

- **Batch**: `21513-b544` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G721-G723`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - OpenTelemetry Collector Contrib `receiver/sqlserverreceiver/README.md`: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/sqlserverreceiver/README.md>
  - OpenTelemetry Collector Contrib `receiver/sqlserverreceiver/documentation.md`: <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/sqlserverreceiver/documentation.md>

## 1. Dual Collection Modes

The Microsoft SQL Server receiver (`sqlserver` / `sqlserverreceiver`) collects metrics and logs/events from SQL Server instances using one of two modes:

1. **Direct Database Connection**: Connects over TDS using `server`, `port`, `username`, and `password` (or datasource) to query DMVs and system catalogs. Works cross-platform (Linux and Windows) and unlocks optional resource attributes such as `sqlserver.db.edition` plus Always On Availability Group replica lag and queue metrics.
2. **Windows Performance Counters (PDH)**: Available only when the Collector runs on Windows; reads local OS performance counters (some counter-backed metrics such as log flush/shrink rates are Windows-only).

## 2. SQL Server Permission Matrix (Direct Connection)

Least-privilege permissions depend on which telemetry signals are enabled:

- **Core Server State**: `VIEW SERVER STATE` (SQL Server pre-2022) or `VIEW SERVER PERFORMANCE STATE` (SQL Server 2022 and later).
- **Per-Index Physical Stats (`sqlserver.index.*`)**: Requires `CONNECT ANY DATABASE` (to enter all current and future user databases) and `VIEW ANY DEFINITION` (to resolve index, object, and schema metadata).
- **Stored Procedure Events (`db.server.top_procedure`, `db.server.procedure_definition`)**: Requires `VIEW ANY DEFINITION` so `OBJECT_SCHEMA_NAME` and `OBJECT_NAME` resolve across databases; rows that resolve to `NULL` are silently skipped rather than raising an error, and system databases (`master`, `tempdb`, `model`, `msdb`) are never reported.

## 3. Sampling, Filtering, and Availability Group Telemetry

- **Procedure Sampling**: `max_procedure_sample_count` (default `1000`, max `10000`) bounds candidate rows read from `sys.dm_exec_procedure_stats`, while `top_procedure_count` (default `250`) selects the top procedures by elapsed time accrued since the prior scrape.
- **Database Filtering**: `databases` and `exclude_databases` filter query/procedure events (`db.server.top_query`, `db.server.query_plan`, `db.server.query_sample`, `db.server.top_procedure`) and per-database metrics inside the SQL query itself, while still reporting idle sessions that block a reported query sample regardless of database.
- **Always On Availability Groups**: Optional direct-connection metrics expose `log_send` and `redo` replica queue rates/sizes and `availability_group.database_replica.secondary_lag` (seconds between hardened log blocks on primary vs secondary).

## 4. Go 1.23+ TLS Certificate Note

Starting with Collector Contrib `v0.121.0` (built on Go 1.23), `crypto/x509.ParseCertificate` rejects server certificates carrying negative serial numbers (`x509: negative serial number`), commonly seen on older SQL Server Docker images or legacy Windows hosts. Recommended remediation order: upgrade the host/cert, align TLS cipher suites and certificates, or (only as a last resort) set `encrypt=disable` in the datasource.
