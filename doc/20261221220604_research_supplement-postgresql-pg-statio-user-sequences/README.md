# Research Supplement: PostgreSQL -- `pg_statio_user_sequences` System View

- **Primary source**: PostgreSQL Official Documentation, Chapter 27 "Monitoring Database Activity" -- Section 27.2 "The Cumulative Statistics System" (`pg_statio_user_sequences`).
- **Canonical URL**: `https://www.postgresql.org/docs/current/monitoring-stats.html#MONITORING-PG-STATIO-ALL-SEQUENCES-VIEW`
- **Track / Batch**: Track H (`H676-H678`) / `21513-b510`
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scope

`pg_statio_user_sequences` exposes per-sequence block-level I/O statistics for every user-defined sequence in the current database. It is defined identically to `pg_statio_all_sequences` except that it filters out system catalog schemas (`pg_catalog`, `information_schema`, and `pg_toast`), focusing exclusively on application-owned sequences (including those backing `SERIAL`, `BIGSERIAL`, and `GENERATED ... AS IDENTITY` columns).

## 2. Schema and Column Semantics

| Column       | Type     | Meaning                                                                                                    |
| ------------ | -------- | ---------------------------------------------------------------------------------------------------------- |
| `relid`      | `oid`    | OID of the sequence relation (`pg_class.oid`).                                                             |
| `schemaname` | `name`   | Name of the schema containing the sequence.                                                                |
| `relname`    | `name`   | Name of the sequence.                                                                                      |
| `blks_read`  | `bigint` | Number of disk blocks read for this sequence (shared buffer misses fetched from OS page cache or storage). |
| `blks_hit`   | `bigint` | Number of buffer hits in PostgreSQL's shared buffers for this sequence.                                    |

Every PostgreSQL sequence is stored on disk as a single-page (8 KiB) relation. Each `nextval()` call that crosses the backend's local sequence cache must read or pin that single page in shared buffers, incrementing either `blks_hit` (if already resident in `shared_buffers`) or `blks_read` (if evicted and reloaded from OS cache/disk).

## 3. Interpreting I/O Counters and Tuning Sequence Access

- **Expected steady state**: Because a sequence occupies only one 8 KiB page, an actively used sequence should exhibit a near-100% shared-buffer hit ratio (`blks_hit / (blks_hit + blks_read)`). Repeated increments in `blks_read` indicate either cold startup or severe `shared_buffers` eviction pressure pushing even hot single-page relations out of memory.
- **High `blks_hit` growth under write concurrency**: Rapid `blks_hit` growth on a single sequence signals high-frequency `nextval()` contention on the sequence's buffer lock and WAL log-sequence updates (PostgreSQL logs one WAL record per 32 `nextval()` advances by default).
- **Mitigating contention with `CACHE`**: Increasing the sequence's per-session `CACHE` parameter (e.g., `ALTER SEQUENCE orders_id_seq CACHE 64;`) lets each backend pre-allocate a batch of sequence numbers in private memory, cutting shared-buffer pins (`blks_hit`) and WAL traffic proportionally at the tradeoff of potential ID gaps on session disconnect or crash.

## 4. Diagnostic Query Pattern

```sql
SELECT
  schemaname,
  relname,
  blks_read,
  blks_hit,
  CASE
    WHEN (blks_read + blks_hit) = 0 THEN NULL
    ELSE round(100.0 * blks_hit / (blks_read + blks_hit), 2)
  END AS hit_ratio_pct
FROM pg_statio_user_sequences
ORDER BY (blks_read + blks_hit) DESC
LIMIT 20;
```

## 5. Operational Notes

- **Cumulative counters**: Values accumulate since cluster start or the last `pg_stat_reset()` / `pg_stat_reset_single_table_counters(oid)` call; monitoring pipelines should compute deltas (`rate()`) rather than relying on lifetime ratios.
- **Complementary views**: Pair `pg_statio_user_sequences` with `pg_sequences` (configuration: `cache_size`, `last_value`, `cycle`) and `pg_stat_io` (PostgreSQL 16+ cluster-wide I/O context breakdown) when diagnosing insert bottlenecks.
