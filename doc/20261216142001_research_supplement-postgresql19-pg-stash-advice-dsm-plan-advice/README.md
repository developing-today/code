# PostgreSQL 19 `contrib/pg_stash_advice`: Dynamic Shared Memory Plan Advice Stashing and Persistence

- **Batch**: `21513-b254` (`Track H`, cells `H334`-`H336`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Overview and Role in PostgreSQL 19

Introduced in PostgreSQL 19 alongside `pg_plan_advice` (Appendix F.30/F.33), `pg_stash_advice` stores query plan advice strings in **dynamic shared memory (DSM)** keyed by query identifier (`query_id`) and applies matching advice automatically during query planning. An advice stash is a named mapping from `query_id` (`bigint`) to `advice_string` (`text`).

### Planning-Time Semantics

- **Planner Hook Only**: Stashed advice is consulted exclusively when a query is planned.
- **Cached Plans Unaffected**: Adding, replacing, or removing a stash entry -- or changing `pg_stash_advice.stash_name` -- does **not** invalidate or alter plans that are already cached in a session.
- **Planner Overhead Caution**: PostgreSQL documentation explicitly notes that allowing the planner to adapt to shifting data distributions is generally desirable, and applying plan advice carries measurable planning overhead even when the resulting plan does not change.

## 2. SQL Management Functions

| Function                                                                      | Return Type                                                    | Behavior                                                                                                                                                                                |
| ----------------------------------------------------------------------------- | -------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pg_create_advice_stash(stash_name text)`                                     | `void`                                                         | Creates a new empty advice stash in shared memory.                                                                                                                                      |
| `pg_drop_advice_stash(stash_name text)`                                       | `void`                                                         | Drops the named stash and all of its entries.                                                                                                                                           |
| `pg_set_stashed_advice(stash_name text, query_id bigint, advice_string text)` | `void`                                                         | Inserts or replaces the plan advice string associated with `query_id` in `stash_name`.                                                                                                  |
| `pg_get_advice_stash_contents(stash_name text)`                               | `setof (stash_name text, query_id bigint, advice_string text)` | Lists every entry in the named stash, or across all stashes when `stash_name` is `NULL`.                                                                                                |
| `pg_start_stash_advice_worker()`                                              | `void`                                                         | Manually starts the background persistence worker so in-memory stashes are saved to disk without requiring an immediate restart (does not load prior disk state when started manually). |

## 3. Configuration Parameters (GUCs)

1. **`pg_stash_advice.persist` (`boolean`, default `on`, postmaster context)**:
   - Controls whether advice stashes and entries are persisted to disk in `pg_stash_advice.tsv` inside the PostgreSQL data directory.
   - When `pg_stash_advice` is loaded via `shared_preload_libraries` with `persist = on`, the background worker starts automatically at server startup and restores persisted stashes.
2. **`pg_stash_advice.persist_interval` (`integer`, default `30`, SIGHUP / `postgresql.conf`)**:
   - Interval in seconds between background worker checks for dirty stash changes to flush to `pg_stash_advice.tsv`.
   - Setting `0` defers disk writes until clean server shutdown.
3. **`pg_stash_advice.stash_name` (`string`, default `''`)**:
   - Selects the active advice stash consulted during query planning for the session. An empty string disables automatic advice application.

## 4. Security and Operational Caveats

- **Visibility of Stash Names and Contents**: Because sessions can set `pg_stash_advice.stash_name`, setting a known stash name can expose the behavior or contents of that stash; operators must assume information embedded in stashed advice strings may become visible to non-privileged users.
- **Upgrade and Lifecycle Hygiene**: Treat stashed advice as temporary tactical stabilization while addressing root causes (statistics targets, extended statistics, index design, or SQL rewrites), and audit `pg_get_advice_stash_contents(NULL)` before major upgrades.

## 5. Primary References

- PostgreSQL 19 Documentation, Appendix F.33 `pg_stash_advice`: https://www.postgresql.org/docs/current/pgstashadvice.html
- PostgreSQL 19 Release Notes (Appendix E.1): https://www.postgresql.org/docs/current/release-19.html
