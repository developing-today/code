# Research Supplement: Berenson et al. (1995) -- A Critique of ANSI SQL Isolation Levels

- **Track / Cells**: Track A (`A652-A654`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Hal Berenson, Phil Bernstein, Jim Gray, Jim Melton, Elizabeth O'Neil, and Patrick O'Neil, _A Critique of ANSI SQL Isolation Levels_, Proc. ACM SIGMOD '95, pp. 1-10, June 1995 (DOI: `10.1145/223784.223785`), arXiv preprint <https://arxiv.org/abs/cs/0701157>

## 1. Executive Summary

Berenson et al. (1995) analyze the ANSI SQL-92 isolation level specification (`READ UNCOMMITTED`, `READ COMMITTED`, `REPEATABLE READ`, `SERIALIZABLE`), which defined isolation levels purely by disallowing three informal phenomena: Dirty Read (`P1`), Non-Repeatable/Fuzzy Read (`P2`), and Phantom (`P3`). The authors demonstrate that ANSI SQL-92's phenomenon definitions are ambiguous, omit critical anomalies such as Dirty Write (`P0`) and Lost Update (`P4`), fail to characterize locking-based isolation levels cleanly, and cannot express multiversion concurrency control (MVCC) isolation levels -- most notably **Snapshot Isolation**, which the paper formally defines.

## 2. Core Critiques & Broadened Phenomena

1. **Strict vs. Broad Phenomenon Interpretations (`A1`/`P1`, `A2`/`P2`, `A3`/`P3`)**:
   - The strict reading of `P1`/`P2`/`P3` only forbids histories where the conflicting transaction commits or aborts in a specific pattern, which fails to forbid anomalies such as Dirty Writes (`P0`: `w1[x] ... w2[x] ... (c1 or a1)`), where rolling back `T1` can overwrite `T2`'s committed update.
   - The authors introduce **Dirty Write (`P0`)** and **Lost Update (`P4`: `r1[x] ... w2[x] ... w1[x] ... c1`)**, and show that every practical isolation level (including `READ UNCOMMITTED`) must prevent `P0` to preserve database consistency under aborts.
2. **Read Skew (`A5A`) and Write Skew (`A5B`)**:
   - **Read Skew (`A5A`)**: `T1` reads `x`, `T2` updates `x` and `y` maintaining a multi-row invariant and commits, then `T1` reads `y` -- observing an inconsistent cross-item state.
   - **Write Skew (`A5B`)**: Two concurrent transactions read overlapping data (`T1` reads `x, y`; `T2` reads `x, y`), then write **disjoint** items (`T1` writes `x`, `T2` writes `y`) and both commit, violating a multi-row constraint even though neither overwrote the other's write set.

## 3. Snapshot Isolation (SI)

Berenson et al. formally define **Snapshot Isolation**:

- Each transaction `T` reads from a consistent committed snapshot taken at `Start(T)` (or first read), never blocking on writers and never blocking writers.
- **First-Committer-Wins**: At commit time, `T` commits only if no concurrent transaction with an overlapping lifespan committed a write to any item in `T`'s write set; otherwise `T` aborts.
- **Trade-off**: Snapshot Isolation eliminates `P0`, `P1`, `P2`, `P4`, and Read Skew (`A5A`), and prevents most phantom anomalies, yet is **not serializable** because it permits **Write Skew (`A5B`)** across disjoint write sets.

## 4. Engineering Takeaways for `developing-today/code`

- **Never Conflate MVCC Snapshot Isolation with `SERIALIZABLE`**: In systems backed by MVCC stores (including PostgreSQL's `REPEATABLE READ`, which implements Snapshot Isolation), multi-row invariants enforced in application logic remain vulnerable to Write Skew (`A5B`) unless guarded by `SELECT ... FOR UPDATE`, explicit materialization of a shared conflict row, or true Serializable Snapshot Isolation (`SSI`).
- **Explicit Anomaly Matrices**: When specifying transaction or scheduler isolation guarantees, enumerate concrete forbidden histories (`P0`, `P4`, `A5A`, `A5B`) rather than relying on informal SQL-92 labels alone.
