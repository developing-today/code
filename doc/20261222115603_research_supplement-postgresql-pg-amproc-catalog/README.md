# Research Supplement: PostgreSQL System Catalog -- pg_amproc

- **Track / Cells**: Track H (`H712-H714`)
- **Batch**: `21513-b537` (`offset-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**: PostgreSQL Documentation, "52.5. `pg_amproc`" (`https://www.postgresql.org/docs/current/catalog-pg-amproc.html`) and "36.16. Interfacing Extensions to Indexes" (`https://www.postgresql.org/docs/current/xindex.html`)

## 1. Executive Summary

`pg_amproc` is the PostgreSQL system catalog that stores **support functions** associated with index access method operator families (`pg_opfamily`). While `pg_amop` maps indexable query operators (`=`, `<`, `@>`, `&&`) to strategy numbers, `pg_amproc` maps the internal C/SQL helper routines (such as B-tree 3-way comparators, hash functions, GiST `consistent`/`union`/`penalty`/`picksplit` callbacks, and GIN `extractValue`/`extractQuery` routines) that an index access method invokes during index builds, probes, splits, and vacuuming.

## 2. Schema and Column Semantics

Each row in `pg_amproc` binds a support function number to a specific `(opfamily, lefttype, righttype)` tuple:

| Column            | Type      | Reference         | Semantics                                                                         |
| ----------------- | --------- | ----------------- | --------------------------------------------------------------------------------- |
| `oid`             | `oid`     | --                | Row identifier                                                                    |
| `amprocfamily`    | `oid`     | `pg_opfamily.oid` | Operator family this support function belongs to                                  |
| `amproclefttype`  | `oid`     | `pg_type.oid`     | Left-hand input data type (for cross-type comparators, else matches indexed type) |
| `amprocrighttype` | `oid`     | `pg_type.oid`     | Right-hand input data type                                                        |
| `amprocnum`       | `int2`    | --                | Access-method-defined support function number (`1..N`)                            |
| `amproc`          | `regproc` | `pg_proc.oid`     | OID of the implementing function                                                  |

### Key Support Function Number Conventions by Access Method

- **B-tree (`btree`)**:
  - `1`: 3-way comparison function returning `<0`, `0`, or `>0` (mandatory).
  - `2`: Sort support (`sortsupport`) function for abbreviated keys and fast in-memory sorting (optional).
  - `3`: `in_range` function for window frame `RANGE` offset clauses (optional).
  - `4`: `equalimage` function indicating whether equality implies bit-for-bit deduplication safety (optional).
  - `5`: `options` function for operator-class-specific index parameters (optional).
- **Hash (`hash`)**:
  - `1`: Standard 32-bit hash function (mandatory).
  - `2`: Extended 64-bit seeded hash function (optional, used by hash partitioning and parallel hash).
- **GiST (`gist`)**: `1` `consistent`, `2` `union`, `3` `compress`, `4` `decompress`, `5` `penalty`, `6` `picksplit`, `7` `same`, `8` `distance`, `9` `fetch`, `10` `options`, `11` `sortsupport`.
- **GIN (`gin`)**: `1` `compare`, `2` `extractValue`, `3` `extractQuery`, `4` `consistent`, `5` `comparePartial`, `6` `triConsistent`, `7` `options`.

## 3. Diagnostic Queries and Planner/Executor Coupling

- **Inspecting support functions for an operator family**:
  ```sql
  SELECT am.amname, opf.opfname,
         p.amprocnum,
         p.amproclefttype::regtype AS left_type,
         p.amprocrighttype::regtype AS right_type,
         p.amproc::regprocedure AS support_fn
  FROM pg_amproc p
  JOIN pg_opfamily opf ON opf.oid = p.amprocfamily
  JOIN pg_am am ON am.oid = opf.opfmethod
  WHERE opf.opfname = 'integer_ops'
  ORDER BY am.amname, p.amprocnum, left_type, right_type;
  ```
- **Deduplication and cross-type safety**: PostgreSQL's B-tree deduplication consults support function `4` (`equalimage`); missing or conservative `equalimage` implementations disable deduplication for types where equal values can differ bitwise (such as `numeric` `1.0` vs `1.00`, or non-deterministic collations).
- **Integrity invariant**: `amproclefttype` and `amprocrighttype` are NOT required to match `pg_proc.proargtypes` literally (for example, GiST `union` takes `internal` rather than the indexed type); `pg_amproc` records the logical operator-family type pair so the index AM can dispatch correctly.

## 4. Verification Notes

- Docs-only research supplement (`compiled_by_producer: false`).
- Integrator verification: confirm PostgreSQL `pg_amproc` documentation URLs resolve and column/support-number mappings match the upstream docs.
