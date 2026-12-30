# Research Supplement: PostgreSQL System View -- `pg_stat_xact_sys_indexes`

- **Issue Tracking**: Refs #21513, Refs #18437, Refs #20785
- **Track / Slot**: Track H (`H697-H699`)
- **Primary Standard**: PostgreSQL Documentation -- _The Cumulative Statistics System_ (`pg_stat_xact_sys_indexes` / `pg_stat_xact_all_indexes`)
- **Related Views**: `pg_stat_sys_indexes`, `pg_stat_xact_all_indexes`, `pg_stat_xact_user_indexes`, `pg_stat_xact_sys_tables`
- **Producer Mode**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Scope and View Definition

PostgreSQL provides the `pg_stat_xact_*` family of statistics views to inspect **in-flight, transaction-local** activity accumulated by the **current backend inside the current transaction** before those counters are flushed to the shared cumulative statistics system at transaction commit or abort.

Crucially, PostgreSQL's catalog surface is asymmetric between tables and indexes:
In PostgreSQL's `system_views.sql`:

- `pg_stat_all_indexes`, `pg_stat_sys_indexes`, and `pg_stat_user_indexes` expose cumulative index scan counters (`idx_scan`, `idx_tup_read`, `idx_tup_fetch`) across all backends.
- For **tables**, PostgreSQL defines `pg_stat_xact_all_tables`, `pg_stat_xact_sys_tables`, and `pg_stat_xact_user_tables` (exposing transaction-local `seq_scan`, `idx_scan`, `n_tup_ins`, `n_tup_upd`, `n_tup_del`, `n_tup_hot_upd`, `n_tup_newpage_upd`).
- For **functions**, PostgreSQL defines `pg_stat_xact_user_functions`.
- For **indexes**, PostgreSQL does **NOT** ship a built-in `pg_stat_xact_sys_indexes` or `pg_stat_xact_all_indexes` view in `pg_catalog`! Instead, transaction-local index scan activity is aggregated at the **table** level in `pg_stat_xact_sys_tables.idx_scan` and `pg_stat_xact_sys_tables.idx_tup_fetch`, while per-index counters exist only in the cumulative views (`pg_stat_sys_indexes` / `pg_stat_all_indexes`, backed by `pg_stat_get_numscans(oid)`, `pg_stat_get_tuples_returned(oid)`, and `pg_stat_get_tuples_fetched(oid)`).

## 2. Exact Underlying Functions and Scope Boundaries

| View / Function                        | Scope                                | Granularity                                            | Exists in `pg_catalog`?                   |
| :------------------------------------- | :----------------------------------- | :----------------------------------------------------- | :---------------------------------------- |
| `pg_stat_sys_indexes`                  | Cumulative (committed + flushed)     | Per system catalog index                               | Yes                                       |
| `pg_stat_xact_sys_tables`              | Current transaction, current backend | Per system catalog table (`idx_scan`, `idx_tup_fetch`) | Yes                                       |
| `pg_stat_get_xact_numscans(oid)`       | Current transaction, current backend | Per relation OID (works on table or index OID!)        | Yes (C function)                          |
| `pg_stat_get_xact_tuples_fetched(oid)` | Current transaction, current backend | Per relation OID (works on table or index OID!)        | Yes (C function)                          |
| `pg_stat_xact_sys_indexes`             | N/A                                  | N/A                                                    | **No** (common schema-hallucination trap) |

## 3. Why This Distinction Matters for Diagnostics & Spec-Gen

1. **Synthesizing Transaction-Local Per-Index Catalog Telemetry**: Although `pg_stat_xact_sys_indexes` does not exist as a built-in catalog view, PostgreSQL's backend `PgStat_TableStatus` tracks per-relation transaction-local counts for indexes as well as tables. Operators and diagnostic tools can query `pg_stat_get_xact_numscans(i.oid)` and `pg_stat_get_xact_tuples_fetched(i.oid)` joined against `pg_index` and `pg_class` (filtering `schemaname IN ('pg_catalog', 'information_schema') OR schemaname ~ '^pg_toast'`) to observe in-transaction catalog index lookups.
2. **No `idx_tup_read` Xact Counter**: Note that `pg_stat_get_xact_tuples_returned(oid)` returns tuples returned by sequential scans (for tables) or index entries returned (for indexes via `pgstat_count_index_scan` / `t_tuples_returned`), whereas `pg_stat_xact_sys_tables` surfaces only `idx_scan` and `idx_tup_fetch`.
3. **Rollback Behavior**: Transaction-local scan counters (`numscans`, `tuples_returned`, `tuples_fetched`) are still folded into cumulative stats even if the transaction aborts, because the I/O and index traversal work physically occurred.
4. **System Catalog Index Filtering**: Matching PostgreSQL's `pg_stat_sys_indexes` predicate requires `n.nspname IN ('pg_catalog', 'information_schema') OR n.nspname ~ '^pg_toast'`.

## 4. Implementation & Audit Checklist for Spec-Gen

- Never emit queries referencing a non-existent `pg_catalog.pg_stat_xact_sys_indexes` view; flag it as invalid in SQL schema validators.
- Route cumulative per-index system catalog telemetry to `pg_stat_sys_indexes` (`idx_scan`, `idx_tup_read`, `idx_tup_fetch`, `last_idx_scan` in PG 16+).
- Route transaction-local system catalog index totals to `pg_stat_xact_sys_tables` (`idx_scan`, `idx_tup_fetch`) or directly to `pg_stat_get_xact_numscans(indexrelid)` when per-index in-transaction granularity is required.
- Preserve the `pg_catalog` / `information_schema` / `^pg_toast` namespace predicate when distinguishing system vs. user indexes.
