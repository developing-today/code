# Research Supplement: PostgreSQL `pg_inherits` System Catalog

- **Batch**: `21513-b642` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H847-H849`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**:
  - PostgreSQL Documentation -- `pg_inherits` (Section 52.27): https://www.postgresql.org/docs/current/catalog-pg-inherits.html

## Overview

The `pg_inherits` system catalog records direct parent-child inheritance relationships for tables and indexes in PostgreSQL, covering both classic table inheritance and declarative table/index partitioning. Indirect (multi-level) inheritance hierarchies are reconstructed by traversing chains of rows in `pg_inherits`.

## Catalog Columns

- **`inhrelid`** (`oid`, references `pg_class.oid`): OID of the child table or index.
- **`inhparent`** (`oid`, references `pg_class.oid`): OID of the parent table or index.
- **`inhseqno`** (`int4`): 1-based ordering index (`1, 2, ...`) specifying the order in which inherited columns are arranged when a child table has multiple direct parents (multiple inheritance). Indexes cannot have multiple inheritance because index inheritance exists only under declarative partitioning.
- **`inhdetachpending`** (`bool`): `true` when a partition is in the middle of an `ALTER TABLE ... DETACH PARTITION CONCURRENTLY` operation; `false` otherwise.

## Practical Schema & Query Considerations

1. **Recursive hierarchy discovery**: Because `pg_inherits` stores only direct edges `(inhparent -> inhrelid)`, tooling inspecting full partition trees or multi-level table inheritance must use a `WITH RECURSIVE` CTE over `pg_inherits` joined with `pg_class`.
2. **Concurrent detach visibility**: Tools auditing active partitions should filter `WHERE NOT inhdetachpending` (or surface pending-detach rows distinctly) so partially detached partitions are not mistaken for steady-state children.
3. **Index vs. table edges**: Joining `pg_class.relkind` distinguishes partitioned/inherited tables (`'r'`, `'p'`) from partitioned/child indexes (`'i'`, `'I'`).

## Applicability to `developing-today/code`

When building PostgreSQL catalog introspectors, migration planners, or partition-management checks in `developing-today/code`, model `pg_inherits` with all four columns (`inhrelid`, `inhparent`, `inhseqno`, `inhdetachpending`) and handle concurrent-detach states explicitly.
