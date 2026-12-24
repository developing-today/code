# Research Supplement: OpenTelemetry Collector Contrib -- `googlecloudspannerreceiver`

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track G (`G703-G705`)
- **Primary Component**: `opentelemetry-collector-contrib/receiver/googlecloudspannerreceiver`
- **Telemetry Signals**: Metrics (Google Cloud Spanner internal `SPANNER_SYS` introspection statistics)
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and Architecture

`googlecloudspannerreceiver` queries Google Cloud Spanner's built-in **`SPANNER_SYS`** introspection tables (`QUERY_STATS_TOP_*`, `READ_STATS_TOP_*`, `TXN_STATS_TOP_*`, `LOCK_STATS_TOP_*`, `OLDEST_ACTIVE_QUERIES`) directly via the Spanner gRPC client API on a configurable interval. Unlike Cloud Monitoring exporters (which report coarse instance-level CPU/storage metrics), `googlecloudspannerreceiver` surfaces fine-grained SQL query latency, lock-conflict wait times, transaction abort counts, and read-shape hotspots as OpenTelemetry metrics.

## 2. Configuration Schema

```yaml
receivers:
  googlecloudspanner:
    collection_interval: 60s
    top_metrics_query_max_rows: 100
    backfill_enabled: false
    cardinality_total_limit: 200000
    hide_topn_lockstats_rowrangestartkey: true
    truncate_text: false
    projects:
      - project_id: my-gcp-project
        service_account_key: /path/to/key.json # optional; omit for ADC / Workload Identity
        instances:
          - instance_id: prod-spanner
            databases:
              - orders-db
```

### 2.1 Key Configuration Parameters

| Field                                  | Default  | Semantics                                                                                                                 |
| :------------------------------------- | :------- | :------------------------------------------------------------------------------------------------------------------------ |
| `collection_interval`                  | `60s`    | Scraping cadence; must align with Spanner's 1-minute `SPANNER_SYS.*_MINUTE` aggregation windows.                          |
| `top_metrics_query_max_rows`           | `100`    | Caps the number of top-N rows fetched per `SPANNER_SYS` table per scrape to bound query cost and metric cardinality.      |
| `cardinality_total_limit`              | `200000` | Upper bound on distinct metric time-series tracked by the receiver's cardinality limiter (0 = unlimited).                 |
| `hide_topn_lockstats_rowrangestartkey` | `false`  | Masks `row_range_start_key` in lock-conflict metrics to prevent leaking PII / primary-key values into telemetry backends. |
| `backfill_enabled`                     | `false`  | When `true`, queries historical `SPANNER_SYS` intervals on startup to backfill gaps (increases initial Spanner CPU load). |
| `projects[].service_account_key`       | ADC      | Optional path to JSON key; omitting it uses Application Default Credentials (Workload Identity / GCE metadata).           |

## 3. Metric Families and IAM Requirements

1. **Metric Families**:
   - `googlecloudspanner.query_stats.*` (execution count, latency, scanned rows, CPU seconds per query fingerprint)
   - `googlecloudspanner.read_stats.*` (read execution count, CPU, returned rows per read shape)
   - `googlecloudspanner.txn_stats.*` (commit count, abort count, commit latency, participants)
   - `googlecloudspanner.lock_stats.*` (lock wait time per row range / column)
2. **Required IAM Permissions**: The collector identity requires `roles/spanner.databaseReader` (specifically `spanner.sessions.create`, `spanner.sessions.delete`, `spanner.databases.select`) on each monitored database -- it does NOT need write permissions.

## 4. Operational Constraints and Security Hazards

- **PII Leakage via Lock Stats**: `LOCK_STATS_TOP_MINUTE` exposes `row_range_start_key`, which can contain user IDs, emails, or account numbers if used as Spanner primary keys. Production configs SHOULD set `hide_topn_lockstats_rowrangestartkey: true`.
- **Cardinality Explosion**: Dynamic SQL queries without bind parameters generate unbounded distinct query text fingerprints. Keep `top_metrics_query_max_rows` and `cardinality_total_limit` explicitly bounded.
- **Spanner CPU Overhead**: Scraping `SPANNER_SYS` consumes real Spanner node CPU; avoid sub-minute `collection_interval` and disable `backfill_enabled` on heavily loaded instances.

## 5. Implementation & Audit Checklist for Spec-Gen

- Default `hide_topn_lockstats_rowrangestartkey: true` in production templates to prevent primary-key PII exposure.
- Enforce `collection_interval >= 60s` and explicit `cardinality_total_limit` bounds.
- Prefer Application Default Credentials / Workload Identity over static `service_account_key` files.
- Grant least-privilege read-only Spanner IAM (`roles/spanner.databaseReader`) per monitored database.
