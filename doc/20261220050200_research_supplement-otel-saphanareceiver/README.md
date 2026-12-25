# Research Supplement: OpenTelemetry Collector Contrib `saphanareceiver`

- **Batch**: `21513-b427` (`offset-producer-seat`)
- **Track / Cells**: Track G (`G565-G567`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - Go Package Reference (`saphanareceiver`): https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/saphanareceiver
  - OpenTelemetry Ecosystem Registry: https://opentelemetry.io/ja/ecosystem/registry/

## 1. Component Overview and Stability

`saphanareceiver` is a metrics receiver in `opentelemetry-collector-contrib` (`receiver/saphanareceiver`) with stability level `alpha` for the `metrics` signal. It fetches runtime telemetry from a SAP HANA database instance by pairing SAP's Go database driver with Go's standard `database/sql` package to execute periodic monitoring queries against system views.

## 2. Configuration Surface

### Required Settings

- `endpoint` (default: `localhost:33015`): Hostname or IP address and port of the target SAP HANA instance.
- `username`: Database user account for monitoring queries.
- `password`: Password for the monitoring user (supply via environment variable or secret reference in production; never commit literal credentials).

### Optional Settings

- `collection_interval` (default: `60s`): Scrape cadence parsed by Go's `time.ParseDuration` (supports `ns`, `us`, `ms`, `s`, `m`, `h`, e.g., `1h30m`).
- `initial_delay` (default: `1s`): Delay before the first collection cycle runs after collector startup.
- `tls`: Client transport security configuration:
  - `insecure` (default: `true`): Disables TLS when `true`; set to `false` to enforce encrypted transport.
  - `ca_file`: Path to the CA certificate used to verify the SAP HANA server certificate when `insecure: false`.
  - `cert_file`: Path to the client TLS certificate for mutual TLS when `insecure: false`.
  - `key_file`: Path to the client TLS private key when `insecure: false`.

## 3. Least-Privilege SAP HANA Provisioning

The receiver documentation recommends creating a restricted monitoring user and dedicated role rather than using an administrative account:

```sql
CREATE RESTRICTED USER otel_monitoring_user PASSWORD <password>;
ALTER USER otel_monitoring_user ENABLE CLIENT CONNECT;
CREATE ROLE OTEL_MONITORING;
GRANT CATALOG READ TO OTEL_MONITORING;
GRANT SELECT ON SYS.<relevant_view> TO OTEL_MONITORING;
```

Enabling `CLIENT CONNECT` on a `RESTRICTED USER` limits access strictly to explicitly granted roles and views (`CATALOG READ` plus targeted `SYS.*` monitoring views).

## 4. Operational and Security Notes

- Because `tls.insecure` defaults to `true`, production deployments traversing untrusted networks should explicitly set `tls.insecure: false` and supply `ca_file` (plus `cert_file`/`key_file` for mTLS).
- Keep `collection_interval` aligned with SAP HANA system-view query overhead and downstream metric cardinality budgets.

## 5. Verification Checklist (Integrator)

- Confirm primary-source URLs above resolve cleanly.
- Confirm ASCII cleanliness (`git diff --check`) and zero secret literals.
