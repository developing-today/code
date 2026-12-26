# Track H Supplement (H91-H93): PostgreSQL Exclusion Constraints, btree_gist & Temporal Range Guards

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (PostgreSQL & Relational Database Internals) -- `H91`, `H92`, `H93`
- **Created**: 2026-12-12T17:34:00Z

## 1. Scope & Motivation

Application-level checks for non-overlapping reservations, active schedules, or
temporal validity windows fail under concurrent transactions unless wrapped in
heavy serialization or table locks. PostgreSQL exclusion constraints
(`EXCLUDE USING gist`) enforce arbitrary pairwise non-conflict invariants
directly inside the storage engine using GiST or SP-GiST indexes.

## 2. `EXCLUDE USING gist` & `btree_gist` Scalar Composition (`H91`)

- **Range Overlap Prevention (`&&`)**: A `UNIQUE` constraint only compares
  exact equality (`=`), which cannot stop `[11:30, 15:00)` and `[14:45, 15:45)`
  from coexisting. An exclusion constraint rejects any row where all listed
  operator comparisons return true against an existing row:
  ```sql
  CREATE EXTENSION IF NOT EXISTS btree_gist;

  CREATE TABLE room_reservation (
    room_id INT NOT NULL,
    during TSRANGE NOT NULL,
    EXCLUDE USING gist (room_id WITH =, during WITH &&)
  );
  ```
- **Why `btree_gist` Is Required**: Built-in GiST operator classes cover range
  and geometric types, not scalar types like `int4`, `bigint`, `text`, or
  `uuid`. Installing the trusted `btree_gist` extension provides GiST operator
  classes for scalar equality (`=`), inequality (`<>`), and nearest-neighbor
  distance (`<->`).
- **Heterogeneous Invariants (`WITH <>`)**: Because `btree_gist` also indexes
  `<>`, an exclusion constraint such as
  `EXCLUDE USING gist (cage WITH =, animal WITH <>)` enforces that every row
  sharing the same `cage` must carry the exact same `animal` value.

## 3. Partial Exclusion Constraints & Operational Trade-Offs (`H92`)

| Pattern                  | SQL Clause                                              | Behavior & Operational Note                                                                  |
| ------------------------ | ------------------------------------------------------- | -------------------------------------------------------------------------------------------- |
| **Partial Exclusion**    | `EXCLUDE USING gist (...) WHERE (status <> 'CANCELED')` | Creates a partial GiST index so canceled or soft-deleted rows do not block new bookings      |
| **Sorted GiST Build**    | Default `btree_gist` sortsupport                        | Builds GiST indexes faster in sorted mode (reversible via `buffering` parameter if needed)   |
| **Access Method Choice** | `GiST` or `SP-GiST`                                     | Using `btree` or `hash` in `EXCLUDE` offers no advantage over a standard `UNIQUE` constraint |

## 4. Empty-Range & `NULL` Edge Cases (`H93`)

- **Empty Ranges Bypass `&&`**: In PostgreSQL, `'empty'::tsrange && anything`
  always evaluates to `false` -- including `'empty' && 'empty'`. An exclusion
  constraint alone therefore allows duplicate empty ranges; pair it with
  `CHECK (NOT isempty(during))` whenever empty intervals are invalid.
- **`NULL` Semantics**: If any column in an exclusion expression evaluates to
  `NULL`, the comparison does not return true and the row is not rejected; add
  `NOT NULL` constraints on key and range columns to prevent silent bypasses.

## 5. Primary References

- PostgreSQL Documentation -- Range Types (Section 8.17.10 Constraints on Ranges):
  https://www.postgresql.org/docs/current/rangetypes.html
- PostgreSQL Documentation -- `btree_gist` Extension (Section F.8):
  https://www.postgresql.org/docs/current/btree-gist.html
- PostgreSQL Documentation -- `CREATE TABLE` (`EXCLUDE` Clause):
  https://www.postgresql.org/docs/current/sql-createtable.html
  | Pattern | SQL Clause | Behavior & Operational Note |
  | --- | --- | --- |
  | **Partial Exclusion** | `EXCLUDE USING gist (...) WHERE (status <> 'CANCELED')` | Creates a partial GiST index so canceled or soft-deleted rows do not block new bookings |
  | **Sorted GiST Build** | Default `btree_gist` sortsupport | Builds GiST indexes faster in sorted mode (reversible via `buffering` parameter if needed) |
  | **Access Method Choice** | `GiST` or `SP-GiST` | Using `btree` or `hash` in `EXCLUDE` offers no advantage over a standard `UNIQUE` constraint |
