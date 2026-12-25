# Research Supplement: PostgreSQL `pg_visibility` -- Visibility Map Inspection, Corruption Checks & Rebuild

- **Batch**: `21513-b162` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H211`-`H213`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [PostgreSQL Documentation: `pg_visibility` -- visibility map information and utilities](https://www.postgresql.org/docs/current/pgvisibility.html), covering how PostgreSQL tracks page-level visibility across three bits (`all_visible`, `all_frozen`, and heap `PD_ALL_VISIBLE`), how to detect visibility map (VM) corruption, and how to safely force a VM rebuild.

## 2. Visibility Map vs. Heap Page Inspection Cost (`H211`)

- **Lightweight VM reads**: `pg_visibility_map(relation, blkno)` reads only the compact visibility map fork to return `all_visible` and `all_frozen` booleans for a given block.
- **Expensive heap scans**: Functions that inspect the heap page header bit `PD_ALL_VISIBLE` (or verify tuple headers inside data pages) are substantially more costly because they must read the relation's full data blocks rather than just the small visibility map.

## 3. Detecting Visibility Map Corruption (`H212`)

- **`pg_check_frozen(relation)`**: Returns the `tid` (`t_ctid`) of any non-frozen tuple found inside a page marked `all-frozen` in the visibility map. A non-empty result proves the visibility map is corrupt.
- **`pg_check_visible(relation)`**: Returns the `tid` of any non-all-visible tuple found inside a page marked `all-visible` in the visibility map. Again, any returned row indicates VM corruption (which can cause wrong index-only scan results or skipped vacuum freeze work).

## 4. Safe Recovery & Privilege Boundaries (`H213`)

- **`pg_truncate_visibility_map(relation)`**: Truncates the visibility map fork for the target relation so that subsequent `VACUUM` runs rebuild it from scratch. Until rebuilt, queries safely treat the visibility map as containing all zeroes (disabling index-only heap skips rather than returning stale/incorrect visibility).
- **Access control**: By default, `pg_visibility` inspection functions are executable only by superusers and members of `pg_stat_scan_tables`, whereas `pg_truncate_visibility_map(relation)` is restricted exclusively to superusers.

## 5. Actionable Engineering & DBA Takeaways

1. **Run `pg_check_frozen` and `pg_check_visible` during incident triage**: After storage glitches, major upgrades, or suspected index-only scan anomalies, verify VM integrity before assuming index corruption alone.
2. **Follow `pg_truncate_visibility_map` with an explicit `VACUUM`**: Truncation immediately restores correctness (all-zero VM), and `VACUUM` restores index-only scan performance.
3. **Avoid running heap-scanning `pg_visibility` checks at peak OLTP load**: Schedule full-table `pg_check_*` runs on standbys or off-peak windows because they read every data block.

## 6. References

- [PostgreSQL Documentation: `pg_visibility` -- visibility map information and utilities](https://www.postgresql.org/docs/current/pgvisibility.html)
