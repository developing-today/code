# Research Supplement: PostgreSQL `pg_statistic_ext_data` System Catalog

- **Track / Cells**: Track H (`H835-H837`)
- **Batch**: `21513-b633` (`code-producer-seat`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: https://www.postgresql.org/docs/current/catalog-pg-statistic-ext-data.html
- **Related View**: https://www.postgresql.org/docs/current/view-pg-stats-ext.html

## Overview

The PostgreSQL system catalog `pg_statistic_ext_data` (Section 52.53) stores the computed statistical data for extended planner statistics objects whose definitions live in `pg_statistic_ext`. While `CREATE STATISTICS` populates `pg_statistic_ext` immediately, the actual serialized data rows in `pg_statistic_ext_data` are built and refreshed by subsequent `ANALYZE` runs.

## Catalog Columns

- `stxoid` (`oid`, references `pg_statistic_ext.oid`): Extended statistics object containing the definition for this data row.
- `stxdinherit` (`bool`): When `true`, the statistics include values from child tables (inheritance/partition hierarchies) rather than only the specified relation.
- `stxdndistinct` (`pg_ndistinct`): Multi-column n-distinct counts, serialized as the internal `pg_ndistinct` type.
- `stxddependencies` (`pg_dependencies`): Functional dependency statistics between columns, serialized as `pg_dependencies`.
- `stxdmcv` (`pg_mcv_list`): Most-common values (MCV) list across column combinations, serialized as `pg_mcv_list`.
- `stxdexpr` (`pg_statistic[]`): Per-expression statistics for non-simple column expressions, serialized as an array of `pg_statistic`.

## Access Control and `pg_stats_ext`

Because `pg_statistic_ext_data` holds raw sample values and common value combinations from table data, direct read access is restricted. PostgreSQL provides the publicly readable `pg_stats_ext` view (joining `pg_statistic_ext_data` with `pg_statistic_ext`) that filters rows to tables owned by the current user and formats `n_distinct`, `dependencies`, `most_common_vals`, `most_common_val_nulls`, `most_common_freqs`, and `most_common_base_freqs` into human-readable columns.
