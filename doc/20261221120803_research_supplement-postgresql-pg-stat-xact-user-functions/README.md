# Research Supplement: PostgreSQL -- `pg_stat_xact_user_functions`

- **Track / Cells**: Track H (`H649-H651`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: _PostgreSQL Documentation -- Section 27.2: The Cumulative Statistics System_, <https://www.postgresql.org/docs/current/monitoring-stats.html>

## 1. Purpose & Semantics

`pg_stat_xact_user_functions` is the **current-transaction** counterpart to `pg_stat_user_functions`. Whereas `pg_stat_user_functions` reports cumulative counts across completed transactions (and reflects a snapshot consistent with the transaction's stats snapshot behavior), `pg_stat_xact_user_functions` counts **only** user-defined function calls executed within the **current transaction** and updates **continuously throughout the transaction** as functions execute.

This makes it directly useful for inspecting live call counts and latency attribution inside long-running transactions, batch migrations, or procedural `DO` blocks before `COMMIT`.

## 2. Schema & GUC Control

`pg_stat_xact_user_functions` exposes the same core columns as `pg_stat_user_functions` for each tracked user function invoked in the active transaction:

- `funcid` (`oid`): OID of the function.
- `schemaname` (`name`): Schema containing the function.
- `funcname` (`name`): Function name.
- `calls` (`bigint`): Number of times the function has been called in the current transaction.
- `total_time` (`double precision`): Total elapsed time spent in the function and all functions it called (milliseconds).
- `self_time` (`double precision`): Elapsed time spent inside the function itself, excluding nested tracked calls (milliseconds).

Collection is governed by the `track_functions` configuration parameter:

- `none` (default): No function statistics are recorded (view returns zero rows).
- `pl`: Tracks procedural-language functions (e.g., PL/pgSQL).
- `all`: Tracks both procedural-language and SQL/C functions (note that simple SQL functions inlined by the planner are not counted as separate calls).

## 3. Diagnostic Patterns

- **Mid-Transaction Hotspot Detection**: Query `SELECT schemaname, funcname, calls, total_time, self_time FROM pg_stat_xact_user_functions ORDER BY self_time DESC;` inside a test transaction before `ROLLBACK` to profile trigger and stored-procedure overhead without polluting committed cumulative counters or requiring superuser access.
- **Inlining Verification**: Comparing `pg_stat_xact_user_functions` under `SET LOCAL track_functions = 'all'` confirms whether a SQL helper function was inlined by the optimizer (absent from the view) or executed as a standalone call.
