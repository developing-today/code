# Research Supplement: PostgreSQL `contrib/pgstattuple`

- **Batch**: `21513-b218` (`offset-producer-seat`)
- **Track / Tasks**: Track H (`H286`, `H287`, `H288`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - PostgreSQL Documentation, _F.35. pgstattuple -- obtain tuple-level statistics_: https://www.postgresql.org/docs/current/pgstattuple.html

## 1. Access Control and Exact Table Scans (`pgstattuple`) (H286)

The `pgstattuple` extension exposes page- and tuple-level physical storage statistics for tables and indexes. Because these functions reveal detailed physical layout information, `EXECUTE` privilege is restricted by default to superusers and members of the predefined `pg_stat_scan_tables` role.

`pgstattuple(regclass)` performs a full sequential scan of the target relation (acquiring only a read lock, so concurrent writes can affect results rather than reflecting an instantaneous MVCC snapshot) and judges a tuple to be "dead" when `HeapTupleSatisfiesDirty` returns false. It returns:

| Column                                                     | Type                | Meaning                                           |
| :--------------------------------------------------------- | :------------------ | :------------------------------------------------ |
| `table_len`                                                | `bigint`            | Physical relation length in bytes                 |
| `tuple_count`, `tuple_len`, `tuple_percent`                | `bigint` / `float8` | Count, total bytes, and percentage of live tuples |
| `dead_tuple_count`, `dead_tuple_len`, `dead_tuple_percent` | `bigint` / `float8` | Count, total bytes, and percentage of dead tuples |
| `free_space`, `free_percent`                               | `bigint` / `float8` | Reusable free space in bytes and percentage       |

Legacy `text`-argument overloads (`pgstattuple(text)`, `pgstatindex(text)`, `pg_relpages(text)`) exist only for backward compatibility and are slated for deprecation in favor of `regclass`.

## 2. Visibility-Map Accelerated Approximation (`pgstattuple_approx`) (H287)

Because `pgstattuple(regclass)` reads every page of a large relation, `pgstattuple_approx(regclass)` provides a lower-I/O alternative:

- **Skipping all-visible pages**: Uses the relation's Visibility Map (VM) to skip pages known to contain only live tuples, estimating their live tuple bytes and free space from Free Space Map (FSM) metadata.
- **Exact vs. estimated outputs**: `table_len`, `dead_tuple_count`, `dead_tuple_len`, and `dead_tuple_percent` remain **exact**, while `approx_tuple_count`, `approx_tuple_len`, `approx_tuple_percent`, `approx_free_space`, and `approx_free_percent` are estimated, accompanied by `scanned_percent` indicating what fraction of pages was physically read.

### Reclaiming Space Semantics

- Standard `VACUUM` converts `dead_tuple_percent` into reusable `free_percent` without shrinking `table_len` back to the OS (except for trailing empty pages).
- Reclaiming `table_len` to the OS requires `VACUUM FULL` (taking an `ACCESS EXCLUSIVE` lock) or an online table rewrite tool.

## 3. Index Inspection (`pgstatindex`, `pgstatginindex`, `pg_relpages`) (H288)

- **`pgstatindex(regclass)`**: Inspects B-tree indexes, returning `version`, `tree_level`, `index_size`, `root_block_no`, `internal_pages`, `leaf_pages`, `empty_pages`, `deleted_pages`, `avg_leaf_density`, and `leaf_fragmentation`.
  - Note that `index_size` normally equals one page more than `internal_pages + leaf_pages + empty_pages + deleted_pages` because it includes the B-tree metapage.
  - Low `avg_leaf_density` or high `leaf_fragmentation` signals B-tree bloat addressable via `REINDEX`.
- **`pgstatginindex(regclass)`**: Inspects GIN indexes, returning `version`, `pending_pages`, and `pending_tuples` (reflecting the GIN `fastupdate` pending list).
- **`pg_relpages(regclass)`**: Returns the physical page count (`bigint`) of a relation.

## 4. Implementation Checklist for Spec-Gen Tooling

- Always invoke `regclass` overloads (`pgstattuple('schema.table'::regclass)`) rather than deprecated `text` signatures.
- Default automated bloat diagnostics on large tables to `pgstattuple_approx(regclass)` and inspect `scanned_percent` alongside exact `dead_tuple_percent`.
- Grant `pg_stat_scan_tables` to least-privilege monitoring roles instead of superuser privileges.
