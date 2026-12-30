# Research Supplement: OpenTelemetry Collector Contrib -- `oracledbreceiver`

- **Batch**: `21513-b402` (Track G, cells `G532-G534`)
- **Primary Sources**:
  - Go Package Reference (`oracledbreceiver`): <https://pkg.go.dev/github.com/open-telemetry/opentelemetry-collector-contrib/receiver/oracledbreceiver>
  - OpenTelemetry Collector Contrib `v$sysmetric` workload rate tracking (`#49749`): <https://github.com/open-telemetry/opentelemetry-collector-contrib/issues/49749>
  - OpenTelemetry Collector Contrib `oracledbreceiver` changelog & release notes (`v0.72.0`): <https://github.com/open-telemetry/opentelemetry-collector-contrib/blob/main/CHANGELOG.md>

## 1. Metric Scraping Model and `v$sysmetric` Coverage

The `oracledbreceiver` scrapes Oracle Database telemetry over SQL queries against dynamic performance views (including `v$sysmetric` and tablespace views) on a configured collection interval. Its metric pipeline (`receiver/oracledbreceiver/metadata.yaml` and `scraper.go`) covers:

- **Transaction & Lock Health**: Consolidates Oracle's separate User Commits, User Rollbacks, and User Transactions per-second counters into `oracledb.transactions`, alongside `oracledb.enqueue_deadlocks`.
- **Tablespace Capacity Sentinel**: Records `-1` for `oracledb.tablespace_size.limit` when a tablespace has no upper limit configured, avoiding false capacity alarms on auto-extensible unlimited tablespaces.
- **Health, Workload & I/O Rates**: Tracks active sessions, cache hit ratios, executions, hard parses, physical I/O, and throughput rates from `v$sysmetric`.

## 2. Operational Pitfalls

- **Partial Scrape Resilience**: Historical bugs (documented in `CHANGELOG.md`) highlighted the importance of isolating per-query failures (such as a failed SQL query text fetch) so a single view error does not abort the entire scrape cycle.
- **Privilege Hygiene**: Monitoring users require minimal read grants on target `V$` views as documented in `receiver/oracledbreceiver/README.md` (tracked in `#32373`).

## 3. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the OpenTelemetry URLs resolve.
