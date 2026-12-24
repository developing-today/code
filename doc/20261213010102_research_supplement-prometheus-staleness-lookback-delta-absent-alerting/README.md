# Track G Supplement (G112-G114): Prometheus Staleness, 5m Lookback Delta & absent() Alerting Pitfalls

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track G (Observability, Telemetry, Metrics & Logging) -- `G112`, `G113`, `G114`
- **Created**: 2026-12-13T01:01:00Z

## 1. Scope & Motivation

PromQL evaluates instant vectors at arbitrary timestamps that rarely align
exactly with scrape timestamps. Prometheus bridges this gap using a **default
5-minute lookback window** (`--query.lookback-delta`) paired with explicit
**staleness markers**. Misunderstanding how these two mechanisms interact
causes slowly scraped infrastructure metrics to vanish from dashboards and
makes fleet-wide `absent()` alerts silently blind.

## 2. Explicit Staleness Markers vs `--query.lookback-delta` (`G112`)

| Scenario                                                   | Prometheus Behavior                                                                                  | Query Impact                                                                                  |
| ---------------------------------------------------------- | ---------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------- |
| **Series disappears or scrape fails (scrape-timestamped)** | Prometheus appends an explicit staleness marker (`StaleNaN`)                                         | Instant queries immediately stop returning the old value, even within the 5m lookback window  |
| **Healthy slow scrape (`scrape_interval > 5m`)**           | No staleness marker written, but newest sample ages past `--query.lookback-delta` (`5m`)             | Plain instant selectors silently drop the healthy series until the next scrape arrives        |
| **Exporter-supplied explicit timestamps**                  | Staleness markers are NOT tracked by default unless `track_timestamps_staleness: true` is configured | Stopped series linger at their last value for the full 5m lookback window before disappearing |

## 3. Handling Slowly Scraped Jobs Without Global Lookback Inflation (`G113`)

- **Avoid Raising Global `--query.lookback-delta`**: Increasing the server-wide
  flag affects every fast and slow job equally, masking delayed scrapes and
  making freshness-sensitive alerts hold stale values longer than intended.
- **Prefer Explicit Range Functions**: For jobs intentionally scraped every
  10--15 minutes, query with `last_over_time(metric[25m])` or
  `last_over_time(up{job="..."}[25m]) == 0` so tolerance is scoped explicitly
  to the slow job.

## 4. `absent()` & `absent_over_time()` Alerting Pitfalls (`G114`)

- **Fleet-Wide Blindness**: `absent(up{job="api"})` returns a sample **only if
  zero** matching series exist. If 49 of 50 instances vanish, one remaining
  instance keeps the selector non-empty and the alert never fires.
- **Per-Entity Presence**: Use `absent_over_time(metric{...}[window])` for
  single-job/single-target presence checks, and compare against an expected
  inventory metric or `count(...) < expected` when individual host identity
  matters.

## 5. Primary References

- Prometheus Documentation -- Querying Basics (Staleness & `track_timestamps_staleness`):
  https://prometheus.io/docs/prometheus/latest/querying/basics/
- Prometheus 2.0 Migration Guide (`--query.lookback-delta` & `absent()`):
  https://prometheus.io/docs/prometheus/2.55/migration/
