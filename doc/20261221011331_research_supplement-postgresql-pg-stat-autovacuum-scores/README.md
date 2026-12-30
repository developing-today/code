# Research Supplement: PostgreSQL `pg_stat_autovacuum_scores` (H619-H621)

- **Batch / Track**: `21513-b468` / Track H (`H619-H621`)
- **Primary Sources**:
  - PostgreSQL 19 Documentation: Routine Vacuuming (`https://www.postgresql.org/docs/current/routine-vacuuming.html`)
  - PostgreSQL 19 Documentation: The Cumulative Statistics System (`https://www.postgresql.org/docs/current/monitoring-stats.html`)
  - pgEdge Engineering Overview: Looking Forward to Postgres 19 Autovacuum Tweaks (`https://www.pgedge.com/blog/looking-forward-to-postgres-19-autovacuum-tweaks`)
- **Related Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Scheduling Model

In PostgreSQL 19, autovacuum workers no longer process candidate tables strictly in catalog (`pg_class`) order. Instead, after the autovacuum launcher selects a database (prioritizing databases approaching transaction ID or multixact wraparound, then those longest without attention), the worker computes a **numeric priority score** for every table in the current database and sorts the candidate list by that score.

`pg_catalog.pg_stat_autovacuum_scores` exposes the current priority score and its underlying component scores with **one row per table in the current database**.

## 2. Score Decomposition

Each table's overall `score` is the **maximum** across five component ratios representing how far past each respective trigger threshold the table has drifted:

1. **Transaction ID (XID) age score**: Urgency for freeze/anti-wraparound vacuum based on XID age.
2. **Multixact ID age score**: Urgency for freeze/anti-wraparound vacuum based on multixact age.
3. **Vacuum dead-tuple score (`vacuum_score`)**: Dead tuples waiting to be reclaimed relative to the table's vacuum threshold.
4. **Vacuum insert score (`vacuum_insert_score`)**: Freshly inserted tuples relative to the insert-vacuum threshold.
5. **Analyze score (`analyze_score`)**: Volume of inserts, updates, and deletes since the last `ANALYZE` relative to the analyze threshold.

Because `score = max(component_scores)`, an append-only table with zero dead tuples can still outrank a high-churn queue table if its `analyze_score` exceeds the queue's `vacuum_score`.

## 3. Operational Inspection

Operators can inspect live prioritization directly in SQL:

```sql
SELECT relname,
       ceil(score) AS score,
       ceil(vacuum_score) AS vacuum_score,
       ceil(vacuum_insert_score) AS insert_score,
       ceil(analyze_score) AS analyze_score
FROM pg_stat_autovacuum_scores
ORDER BY score DESC
LIMIT 20;
```

## 4. Specification and Design Implications for `developing-today/code`

1. **Observable Priority Queues**: Background maintenance schedulers (compaction, GC, index rebuilds) should expose both the composite priority score and each normalized component ratio in a read-only diagnostic view.
2. **Max-Ratio Normalization**: Normalizing heterogeneous urgency signals (space reclamation vs. wraparound safety vs. statistics freshness) by their trigger thresholds produces a dimensionless, comparable score without hiding which dimension drove scheduling.
