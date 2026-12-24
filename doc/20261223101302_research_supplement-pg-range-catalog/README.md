# Research Supplement: PostgreSQL System Catalog -- `pg_range`

- **Batch**: `21513-b579` (`code-producer-seat`, backfill of released `21513-b578` cells)
- **Track / Items**: Track H (`H766-H768`)
- **Primary Source**:
  - PostgreSQL Documentation, Section 52.43: `pg_range` -- https://www.postgresql.org/docs/current/catalog-pg-range.html
- **Scope**: Additive documentation supplement (`compiled_by_producer: false`). Refs #21513, Refs #18437, Refs #20785.

## 1. Purpose of `pg_range`

The PostgreSQL system catalog `pg_range` stores metadata describing range types in addition to their base entries in `pg_type`. Every built-in or user-defined range type (`CREATE TYPE ... AS RANGE`) has a corresponding row in `pg_range` linking the range type to its element subtype, its companion multirange type, its ordering semantics, and its constructor/helper functions.

## 2. Core Columns and Catalog Relationships

- **Type Identity (`pg_type.oid`)**:
  - `rngtypid`: OID of the range type itself.
  - `rngsubtype`: OID of the element (subtype) bounded by the range.
  - `rngmultitypid`: OID of the companion multirange type automatically associated with this range type.
- **Ordering Semantics**:
  - `rngsubopc` (references `pg_opclass.oid`): Subtype operator class used for range comparisons.
  - `rngcollation` (references `pg_collation.oid`): Collation used for range comparisons (`0` if the subtype is not collatable). Together, `rngsubopc` and `rngcollation` define the total ordering for range bounds.
- **Range & Multirange Constructors (`regproc`, references `pg_proc.oid`)**:
  - `rngconstruct2`: 2-argument range constructor `(lower, upper)`.
  - `rngconstruct3`: 3-argument range constructor `(lower, upper, flags)`.
  - `rngmltconstruct0`: 0-argument multirange constructor (empty multirange).
  - `rngmltconstruct1`: 1-argument multirange constructor (single range to multirange; also used as a cast function).
  - `rngmltconstruct2`: 2-argument multirange constructor (array of ranges).
- **Discrete Canonicalization & Index Penalty Helpers (`regproc`)**:
  - `rngcanonical`: Function converting a discrete range value into canonical form (`0` for continuous ranges).
  - `rngsubdiff`: Optional function returning the difference between two subtype values as `double precision` (`0` if omitted); recommended to improve GiST index performance on range columns.

## 3. Schema-Introspection & Indexing Takeaways

1. **GiST Performance Audits**: Querying `pg_range WHERE rngsubdiff = 0` identifies custom range types lacking a subtype-difference function, which can degrade GiST split quality and query latency.
2. **Discrete vs. Continuous Semantics**: Checking `rngcanonical <> 0` reliably distinguishes discrete ranges (whose inclusive/exclusive bounds normalize) from continuous ranges in schema-generation tools.
3. **Multirange Co-Discovery**: Joining `pg_range.rngmultitypid` to `pg_type` lets ORMs and spec generators discover paired multirange types automatically without string-naming heuristics.
