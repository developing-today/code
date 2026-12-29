# Research Supplement: PostgreSQL `pg_visibility` -- Visibility Map Inspection, Corruption Checks & Rebuild

- **Batch**: `21513-b146` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H190`-`H192`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes PostgreSQL's `pg_visibility` extension -- inspecting per-block visibility map (VM) bits vs. page-level `PD_ALL_VISIBLE` flags, detecting VM corruption via `pg_check_visible` and `pg_check_frozen`, and recovering via `pg_truncate_visibility_map` -- from the official [PostgreSQL `pg_visibility` documentation](https://www.postgresql.org/docs/current/pgvisibility.html).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Visibility Map Inspection & Heap-Read Cost

- **Three Visibility Bits**: PostgreSQL tracks page-level visibility across the compact visibility map (`all-visible` and `all-frozen` bits) and the heap page header (`PD_ALL_VISIBLE`).
- **VM-Only vs. Heap-Scanning Cost**:
  - `pg_visibility_map(relation regclass, blkno bigint)` reads only the compact visibility map and returns `all_visible` and `all_frozen` booleans.
  - Functions that also report `PD_ALL_VISIBLE` or verify heap tuples must read every data block of the relation and are **significantly more expensive** than VM-only queries.

### 2.2 Corruption Detection, Recovery & Privilege Boundaries

- **`pg_check_visible(relation regclass)`**: Returns the TIDs (`setof tid`) of any non-all-visible tuples residing on pages marked `all-visible` in the VM. A non-empty result proves the visibility map is **corrupt**.
- **`pg_check_frozen(relation regclass)`**: Returns the TIDs (`setof tid`) of any non-frozen tuples residing on pages marked `all-frozen` in the VM. A non-empty result proves the visibility map is **corrupt**.
- **`pg_truncate_visibility_map(relation regclass)`**: Truncates the visibility map for the relation to force a rebuild (via subsequent `VACUUM`). Until rebuilt, queries treat the VM as containing all zeroes (disabling index-only scan heap-skipping until `VACUUM` repopulates it).
- **Access Control**: Inspection and check functions are executable by superusers and members of `pg_stat_scan_tables`, whereas `pg_truncate_visibility_map` is restricted **strictly to superusers**.

## 3. Architecture & Operational Guardrails

| Hazard                                                             | Root Cause                                                                                                          | Guardrail                                                                                                                                                     |
| ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Silent wrong results from index-only scans or missed freeze vacuum | Corrupt visibility map falsely marking pages `all-visible` or `all-frozen` after storage/OS bugs                    | Run `pg_check_visible` and `pg_check_frozen` during post-incident integrity audits; if any TIDs return, run `pg_truncate_visibility_map` followed by `VACUUM` |
| Production I/O saturation from routine monitoring                  | Polling `PD_ALL_VISIBLE` or `pg_check_*` functions continuously on multi-terabyte tables                            | Use VM-only functions (`pg_visibility_map` / summary views) for routine telemetry and schedule full heap checks off-peak or on replicas                       |
| Sudden latency spike after VM truncation                           | Calling `pg_truncate_visibility_map` clears all VM bits, forcing index-only scans to fetch heap pages until rebuilt | Immediately follow `pg_truncate_visibility_map(rel)` with `VACUUM rel` during a maintenance window                                                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [F.38. `pg_visibility` -- visibility map information and utilities -- PostgreSQL Documentation](https://www.postgresql.org/docs/current/pgvisibility.html)
