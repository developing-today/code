# PostgreSQL 19 `contrib/pg_plan_advice`: `EXPLAIN (PLAN_ADVICE)` and Planner Control Mini-Language

- **Batch**: `21513-b256` (`Track H`, cells `H337`-`H339`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete research supplement (`compiled_by_producer: false`)

## 1. Overview and Module Loading

Introduced in PostgreSQL 19 (Appendix F.30, authored by Robert Haas), **`pg_plan_advice`** lets operators describe, reproduce, and selectively constrain query planner decisions using a structured **"plan advice" mini-language** -- and serves as the foundation for automatic per-`query_id` stashing in `pg_stash_advice` (Appendix F.33).

The module can be loaded at three scopes:

1. **System-wide**: Add `pg_plan_advice` to `shared_preload_libraries` and restart the server.
2. **Session default**: Add `pg_plan_advice` to `session_preload_libraries` for new sessions.
3. **Ad-hoc session**: Execute `LOAD 'pg_plan_advice';` inside an individual session.

## 2. Generating and Inspecting Advice with `EXPLAIN (PLAN_ADVICE)`

Once loaded, `EXPLAIN` accepts the **`PLAN_ADVICE`** option, which memorializes the planner's chosen decisions as a compact advice string:

```sql
EXPLAIN (COSTS OFF, PLAN_ADVICE)
SELECT * FROM join_fact f JOIN join_dim d ON f.dim_id = d.id;
```

Representative output includes a `Generated Plan Advice:` block containing advice tags such as:

| Advice Tag        | Meaning                                                                                |
| ----------------- | -------------------------------------------------------------------------------------- |
| `JOIN_ORDER(f d)` | `f` is the driving relation, and the first relation joined to it is `d`.               |
| `HASH_JOIN(d)`    | `d` appears on the inner side of a Hash Join.                                          |
| `SEQ_SCAN(f d)`   | Both `f` and `d` are accessed via Sequential Scans.                                    |
| `NO_GATHER(f d)`  | Neither `f` nor `d` appears beneath a `Gather` or `Gather Merge` parallel worker node. |

## 3. Applying Selective Advice and Reading Feedback

Rather than pinning every planner decision, PostgreSQL documentation recommends taking a generated advice string and extracting only the minimal subset required (for example, fixing join order while leaving scan methods flexible):

```sql
SET pg_plan_advice.advice = 'JOIN_ORDER(f d)';
EXPLAIN (COSTS OFF)
SELECT * FROM join_fact f JOIN join_dim d ON f.dim_id = d.id;
```

- **Supplied Advice Visibility**: Even without specifying `PLAN_ADVICE` in `EXPLAIN`, PostgreSQL displays the supplied plan advice so readers know the plan was constrained. Setting `pg_plan_advice.always_explain_supplied_advice = false` suppresses this display when desired.
- **Per-Tag Feedback**: For each supplied advice element, `EXPLAIN` annotates whether it took effect (for example, `/* matched */` when targets `f` and `d` were found and the resulting plan conforms to the advice).

## 4. Operational Guardrails

- **Constrain Only When Necessary**: Constraining the planner prevents it from adapting automatically as table sizes, histograms, and indexes evolve; apply plan advice only when the benefit clearly outweighs the risk of plan lock-in.
- **Pair with `pg_stash_advice` Carefully**: For recurring queries that cannot be edited to issue `SET pg_plan_advice.advice`, use `pg_stash_advice` (F.33) with a clear expiration and review cadence.

## 5. Primary References

- PostgreSQL 19 Documentation, Appendix F.30 `pg_plan_advice`: https://www.postgresql.org/docs/current/pgplanadvice.html
- PostgreSQL 19 Release Notes (Appendix E.1): https://www.postgresql.org/docs/current/release-19.html
