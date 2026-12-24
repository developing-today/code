# Research Supplement: OpenTelemetry Collector Contrib `oracledbreceiver`

- **Batch**: `21513-b429` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G568-G570`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Go Package Reference (`oracledbreceiver`, v0.167.0): https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/oracledbreceiver
  - Receiver Documentation (`documentation.md`): https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/oracledbreceiver/documentation.md

## 1. Connection and Polling Configuration

`oracledbreceiver` supports two connection modes (Primary and Secondary; if both are set, Primary takes precedence). The Secondary configuration specifies:

- `endpoint`: Oracle DB server address in `host:port` format.
- `service`: Target Oracle DB service name.
- `username` and `password`: Database credentials (inject via secret/env reference in production; never commit literals).

Key optional runtime settings:

- `collection_interval` (default: `10s`): Scrape interval for emitting metrics.
- `initial_delay` (default: `1s`): Startup delay before the first scrape.
- `timeout` (default: `0`, disabled): Per-request timeout for Oracle DB queries.
- `allowed_comment_keys` (default: `[]`): Allowlist for leading block-comment SQL comment extraction (disabled unless explicitly configured; comments outside the leading block are ignored).

## 2. Multitenant CDB/PDB Semantics and Metric Surface

For Container Database (CDB) multitenant deployments, `oracledbreceiver` supports per-Pluggable Database (PDB) attribution via the opt-in `oracle.db.pdb` attribute:

- On CDB-root connections, emits one data point per PDB when enabled; on direct-PDB connections, emits the PDB name; emits a single instance-wide data point when disabled.
- Default metrics include `oracledb.executions` (total user and recursive SQL execution calls) and `enqueue_deadlocks` (session table/row lock deadlocks), each toggleable via `metrics.<metric_name>.enabled: false`.
- Event pipelines cover `db.server.query_sample`, `db.server.top_query`, `db.server.query_plan`, `db.server.session.wait_sample`, and `db.server.top_procedure`.

## 3. Least-Privilege Database Grants (Self-Managed vs. AWS RDS)

- **Self-Managed Oracle**: Grant targeted `SELECT` privileges on `V_$SESSION`, `V_$SYSSTAT`, `V_$RESOURCE_LIMIT`, `V_$OSSTAT`, `DBA_TABLESPACES`, and (for query/lock event collection) `V_$SQL`, `V_$SQL_PLAN_STATISTICS_ALL`, `V_$LOCK`, `V_$SESSION_EVENT`, and `DBA_OBJECTS`.
- **AWS RDS for Oracle**: Use `rdsadmin.rdsadmin_util.grant_sys_object(...)` (e.g., for `V_$SYSMETRIC`, `V_$CON_SYSMETRIC`, and required `V_$` views) because direct `SYS` grants are restricted in RDS.

## 4. Verification Checklist (Integrator)

- Confirm both primary-source URLs above resolve cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero secret literals.
