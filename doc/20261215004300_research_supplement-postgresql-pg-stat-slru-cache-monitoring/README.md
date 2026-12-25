# Research Supplement: PostgreSQL `pg_stat_slru` -- SLRU Internal Cache Monitoring

- **Batch**: `21513-b182` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H238`-`H240`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [PostgreSQL Documentation: 27.2. The Cumulative Statistics System (`pg_stat_slru`)](https://www.postgresql.org/docs/current/monitoring-stats.html), [pgPedia: `pg_stat_slru`](https://pgpedia.info/p/pg_stat_slru.html), and [PostgreSQL SLRU Observability Reference](https://www.dynatrace.com/hub/detail/postgresdb-remote-monitoring/), detailing how PostgreSQL exposes activity across its internal Simple Least-Recently-Used (SLRU) caches.

## 2. What `pg_stat_slru` Monitors (`H238`)

- **Internal metadata caches**: Introduced in PostgreSQL 13, `pg_stat_slru` reports one row per internal SLRU cache (such as transaction status, subtransactions, commit timestamps `CommitTs`, and multixact caches) that operate outside the main `shared_buffers` pool.
- **Core counter columns**:
  - `blks_zeroed`: blocks zeroed during initialization.
  - `blks_hit`: lookups satisfied directly from the SLRU cache without disk I/O.
  - `blks_read`: disk blocks read into the SLRU cache on cache misses.
  - `blks_written`: SLRU cache blocks written out to disk.
  - `blks_exists`: blocks checked for existence.
  - `flushes` & `truncates`: cache flush and truncation operations, plus `stats_reset` timestamp.

## 3. Resetting Counters & Diagnosing SLRU Thrashing (`H239`)

- **Targeted or global reset**: Calling `pg_stat_reset_slru(target text)` resets counters for a single named SLRU cache, whereas passing `NULL` (or omitting `target`) resets all counters in `pg_stat_slru` across every SLRU cache.
- **Spotting subtransaction or multixact pressure**: Rising `blks_read` relative to `blks_hit` in `pg_stat_slru` signals SLRU cache thrashing -- a classic symptom of deep `SAVEPOINT` nesting (subtransaction overflow) or heavy concurrent row-locking (`MultiXact`) workloads.

## 4. Operational Integration (`H240`)

- **Delta-based alerting**: Because `pg_stat_slru` counters are cumulative since `stats_reset`, monitoring agents should compute per-interval rates (`blks_read / (blks_hit + blks_read)`) per SLRU `name` rather than alerting on raw totals.
- **Complement to `pg_stat_io`**: `pg_stat_slru` isolates metadata-cache I/O misses that otherwise blend into general backend read latency during transaction-heavy incidents.

## 5. Actionable Engineering Takeaways

1. **Track `blks_read` vs `blks_hit` per SLRU `name` in dashboards**: Rapidly distinguishes `Subtrans`/`MultiXact` SLRU thrashing from normal table/index buffer misses.
2. **Use `pg_stat_reset_slru(name)` during load-test baselines**: Isolates before/after SLRU cache behavior when tuning SLRU buffer sizes or refactoring `SAVEPOINT`-heavy code paths.
3. **Investigate spikes in `blks_read` on subtransaction caches immediately**: Often points directly to long-running transactions combined with nested exception blocks in PL/pgSQL.

## 6. References

- [PostgreSQL Documentation: 27.2. The Cumulative Statistics System (`pg_stat_slru`)](https://www.postgresql.org/docs/current/monitoring-stats.html)
- [pgPedia: `pg_stat_slru`](https://pgpedia.info/p/pg_stat_slru.html)
- [Dynatrace Hub: PostgreSQL Monitoring (`pg_stat_slru` metrics)](https://www.dynatrace.com/hub/detail/postgresdb-remote-monitoring/)
