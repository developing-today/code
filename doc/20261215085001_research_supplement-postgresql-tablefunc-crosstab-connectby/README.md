# PostgreSQL `tablefunc` (`contrib/tablefunc`)

- **Track / Cells**: Track H (`H259`, `H260`, `H261`)
- **Batch**: `21513-b198` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Set-Returning Table Functions

`tablefunc` is a trusted PostgreSQL contrib extension (installable by non-superusers with `CREATE` privilege via `CREATE EXTENSION tablefunc;`) providing set-returning functions for pivoting, hierarchical display, and Gaussian sampling:

1. **`crosstab(sql text) -> setof record`**:
   - Pivots long-format rows (`row_name, category, value`) into wide columns, emitting one output row per consecutive group of input rows sharing `row_name` and filling value columns left to right.
   - Requires an explicit `AS alias(row_name type, col1 type, ...)` column definition list in the `FROM` clause.
2. **`crosstab(source_sql text, category_sql text) -> setof record`**:
   - Two-argument form that maps each input row's category into the exact output column position defined by `category_sql`, cleanly handling sparse/missing categories as `NULL` instead of shifting values left.
3. **`crosstabN(sql text) -> setof table_crosstab_N`**:
   - Predefined wrappers (`crosstab2`, `crosstab3`, `crosstab4`) for text-typed columns that avoid repeating `AS (...)` in every query; users can declare custom composite return types backed by `'$libdir/tablefunc', 'crosstab'`.
4. **`connectby(relname, keyid_fld, parent_keyid_fld [, orderby_fld], start_with, max_depth [, branch_delim]) -> setof record`**:
   - Traverses parent-child trees starting at `start_with` up to `max_depth` (`0` = unlimited), optionally ordering siblings via `orderby_fld` and emitting delimited branch paths.
5. **`normal_rand(numvals integer, mean float8, stddev float8) -> setof float8`**:
   - Produces `numvals` normally distributed (Gaussian) floating-point values (rejects negative `numvals` since PostgreSQL 14).

## 2. Primary Sources

- PostgreSQL Documentation -- `F.45. tablefunc`: https://www.postgresql.org/docs/current/tablefunc.html
