# Research Supplement: PostgreSQL Free Space Map (`_fsm`) -- Tree Layout & `pg_freespacemap`

- **Batch**: `21513-b114` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H148`-`H150`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL's per-relation Free Space Map (`_fsm`) fork architecture, binary-tree search structure, and inspection tooling from [PostgreSQL Documentation: Free Space Map](https://www.postgresql.org/docs/current/storage-fsm.html) and [PostgreSQL Documentation: `pg_freespacemap`](https://www.postgresql.org/docs/current/pgfreespacemap.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 `_fsm` Fork & Binary-Tree Aggregation

- **Per-Relation Fork**: Every heap and index relation -- **except hash indexes** -- maintains a Free Space Map stored alongside the main data file with the `_fsm` suffix (e.g., `base/<db_oid>/<relfilenode>_fsm`).
- **One-Byte Page Granularity**: Bottom-level FSM pages store available free space for each heap or index page using **one byte per page** (rounded down to 1/256th of `BLCKSZ`, i.e., 32-byte increments for standard 8 KB pages).
- **Multi-Level Max-Tree**: FSM pages form a tree where upper-level FSM pages aggregate lower-level FSM pages. Inside each FSM page is an array-backed binary tree (1 byte per node) where every non-leaf node stores the **maximum** of its two children; thus the root holds the maximum free space available anywhere beneath it, allowing fast `O(log N)` search for a page with sufficient room for a new tuple.

### 2.2 Approximate Semantics, Index Behavior & `pg_freespacemap`

- **Heap vs. Index Tracking**: For heap tables, FSM values represent approximate free bytes on each page (updated by `VACUUM` and during normal inserts/updates). For indexes, the FSM tracks **entirely unused pages** rather than partial intra-page free space, so values only indicate whether an index page is empty or in-use.
- **Inspection (`pg_freespacemap`)**: The built-in `pg_freespacemap` contrib module exposes `pg_freespace(rel regclass, blkno bigint)` and `pg_freespace(rel regclass)` (returning `(blkno, avail)` rows) to inspect recorded free space per page. Access is restricted by default to superusers and members of `pg_stat_scan_tables`.

## 3. Architecture & Operational Guardrails

| Hazard                                                           | Root Cause                                                                                                                  | Guardrail                                                                                                               |
| ---------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------- |
| Table bloat despite deleted rows                                 | `VACUUM` lags behind deletes/updates, leaving stale FSM entries so new inserts extend the relation instead of reusing pages | Tune autovacuum thresholds and monitor reclaimable page space with `pg_freespacemap`                                    |
| Misinterpreting index `pg_freespace()` output as intra-page fill | Index FSM tracks only completely empty recyclable pages, not partial page slack                                             | Use `pgstattuple` (`pgstatindex`) for B-tree page density analysis; treat index FSM strictly as empty-page availability |
| Treating `pg_freespace()` bytes as exact free-space accounting   | FSM stores 1-byte quantized estimates (32-byte steps on 8 KB pages) and is lazily updated                                   | Use `pg_freespace()` for fast bloat/reuse diagnostics, not exact byte-level sizing                                      |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Free Space Map -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/storage-fsm.html)
- [`pg_freespacemap` -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/pgfreespacemap.html)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Table bloat despite deleted rows | `VACUUM` lags behind deletes/updates, leaving stale FSM entries so new inserts extend the relation instead of reusing pages | Tune autovacuum thresholds and monitor reclaimable page space with `pg_freespacemap` |
  | Misinterpreting index `pg_freespace()` output as intra-page fill | Index FSM tracks only completely empty recyclable pages, not partial page slack | Use `pgstattuple` (`pgstatindex`) for B-tree page density analysis; treat index FSM strictly as empty-page availability |
  | Treating `pg_freespace()` bytes as exact free-space accounting | FSM stores 1-byte quantized estimates (32-byte steps on 8 KB pages) and is lazily updated | Use `pg_freespace()` for fast bloat/reuse diagnostics, not exact byte-level sizing |
