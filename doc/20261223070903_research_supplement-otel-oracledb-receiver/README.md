# OpenTelemetry Collector Contrib: Oracle DB Receiver (`oracledbreceiver`)

- **Batch**: `21513-b585` (`Track G`, cells `G775-G777`)
- **Primary References**:
  - Go package documentation (`oracledbreceiver`): `https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/oracledbreceiver`
  - Upstream receiver metric/event documentation: `https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/receiver/oracledbreceiver/documentation.md`

## Scope and Telemetry Architecture

The `oracledbreceiver` component in `opentelemetry-collector-contrib` periodically queries an Oracle Database host over SQL to emit OpenTelemetry metrics and database observability events. It supports standalone Oracle instances, Container Database (CDB) multitenant deployments (both CDB-root and direct Pluggable Database / PDB connections), Automatic Storage Management (ASM) metrics, AWS RDS for Oracle, and Kerberos authentication.

## Connection Modes and Core Configuration

`oracledbreceiver` supports two mutually prioritized connection configuration styles (if both are supplied, the primary option takes precedence):

| Parameter               | Default / Format                         | Role                                                                                                         |
| ----------------------- | ---------------------------------------- | ------------------------------------------------------------------------------------------------------------ |
| `endpoint`              | `host:port` (required in primary config) | Oracle Database server listener address.                                                                     |
| `service`               | string (required)                        | Target Oracle Database service name.                                                                         |
| `username` / `password` | credentials (required)                   | Monitoring user credentials (special characters allowed; Kerberos auth also supported via `KerberosConfig`). |
| `datasource`            | `oracle://user:pass@host:port/SERVICE`   | Secondary DSN connection string form.                                                                        |
| `collection_interval`   | `10s`                                    | Scraping cadence for emitted metrics.                                                                        |
| `initial_delay`         | `1s`                                     | Startup delay before the first scrape cycle.                                                                 |
| `timeout`               | `0` (disabled)                           | Per-request timeout for Oracle DB queries.                                                                   |

Selective metric toggling is supported under `metrics:` (for example, enabling `oracledb.query.physical_read_requests` or disabling `oracledb.query.cpu_time`).

## Required Dictionary Grants and Deployment Nuances

Collecting metrics and events requires explicit read-only `SELECT` grants on Oracle dynamic performance (`V_$*`) and dictionary views:

- **Core Metrics Views**: `V_$SESSION`, `V_$SYSSTAT`, `V_$RESOURCE_LIMIT`, `V_$OSSTAT`, `DBA_TABLESPACES` (and `V_$SYSMETRIC` / `V_$CON_SYSMETRIC` for system and container metrics).
- **AWS RDS for Oracle**: Grants are issued via `EXEC rdsadmin.rdsadmin_util.grant_sys_object('V_$SYSMETRIC', '<username>', 'SELECT', false);` and equivalent calls for `V_$CON_SYSMETRIC` and related dictionary views.
- **CDB-Root vs. Direct-PDB Metric Divergence**: When Oracle auto-tunes parameters such as DML locks, `v$parameter` on a direct-PDB connection can report computed numeric values (e.g., `354` or `1416`) rather than `-1` (unlimited) as reported by a CDB-root or standalone connection; alerting thresholds must account for connection topology.

## Database Events and SQL Comment Extraction

Beyond periodic metrics, `oracledbreceiver` supports structured database events:

- `db.server.query_sample`
- `db.server.top_query`
- `db.server.query_plan`
- `db.server.session.wait_sample`
- `db.server.top_procedure`

**SQL Comment Extraction** is opt-in and disabled by default:

1. When `allowed_comment_keys` is empty or unset, no SQL comments are extracted.
2. Only keys explicitly listed in `allowed_comment_keys` are emitted; all other keys are ignored.
3. Only **leading** block comments are parsed; comments appearing later in the SQL text are ignored.
