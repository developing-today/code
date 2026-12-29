# Research Supplement: OpenTelemetry Collector Contrib -- SAP HANA Receiver (`saphanareceiver`)

- **Batch**: `21513-b575` (`code-producer-seat`)
- **Track / Items**: Track G (`G763-G765`)
- **Primary Sources**:
  - Go Package Documentation (`saphanareceiver`) -- https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/saphanareceiver
  - SAP `go-hdb` Driver -- https://github.com/SAP/go-hdb
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Component Overview and Architecture

`saphanareceiver` is an OpenTelemetry Collector Contrib metrics receiver (stability: `alpha` for metrics, Apache-2.0) that scrapes monitoring statistics from a SAP HANA database instance. Rather than requiring an external exporter sidecar, it connects directly using SAP's `go-hdb` driver integrated with Go's standard `database/sql` interface and executes a set of SQL monitoring queries (defined in `queries.go`) against SAP HANA system views (`SYS.*`).

## 2. Least-Privilege Database Provisioning

To minimize credential blast radius, the receiver documentation prescribes provisioning a dedicated restricted monitoring user and role in SAP HANA:

1. Create a restricted user (`CREATE RESTRICTED USER otel_monitoring_user PASSWORD <password>`).
2. Enable client connectivity (`ALTER USER otel_monitoring_user ENABLE CLIENT CONNECT`).
3. Create a monitoring role (`CREATE ROLE OTEL_MONITORING`) and grant read-only catalog/view privileges (`GRANT CATALOG READ TO OTEL_MONITORING`, plus `GRANT SELECT ON SYS.<view>` for the required monitoring views).

## 3. Configuration Surface and Defaults

- **Required Settings**:
  - `endpoint` (default: `localhost:33015`): Hostname/IP address and port of the target SAP HANA instance.
  - `username` and `password`: Credentials for the monitoring user.
- **Optional Settings**:
  - `collection_interval` (default: `60s`): Scrape cadence parsed via Go's `time.ParseDuration` (`ns`, `us`, `ms`, `s`, `m`, `h`).
  - `initial_delay` (default: `1s`): Startup delay before the first scrape cycle executes.
  - `tls`: Transport security block with `insecure` (default: `true`), plus `ca_file`, `cert_file`, and `key_file` (evaluated when `insecure: false` for server verification and client-certificate authentication).

## 4. Metric-Gated Query Execution

Metric definitions and default enablement flags are generated in `metadata.yaml` and `internal/metadata`. Notably, `saphanareceiver` implements query-level short-circuiting: if every metric produced by a particular monitoring query is configured with `enabled: false`, the receiver skips executing that SQL query entirely during scrape intervals, reducing database overhead.

## 5. Telemetry & Fleet Integration Takeaways

1. **TLS Hardening Default Trap**: Because `tls.insecure` defaults to `true`, production deployment specs should explicitly require `tls.insecure: false` alongside `ca_file` (and mTLS `cert_file`/`key_file` where enforced).
2. **Least-Privilege Auditability**: Using `CREATE RESTRICTED USER` plus a narrow `OTEL_MONITORING` role provides a clean, verifiable boundary for database-monitoring specs.
3. **Cost-Aware Metric Toggling**: Disabling unneeded metrics in config directly eliminates their backing `SYS.*` queries, making metric-enablement profiles an effective lever for controlling HANA monitoring load.
