# Research Supplement: PostgreSQL `pg_cast` System Catalog

- **Batch**: `21513-b542` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H718-H720`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - PostgreSQL Documentation, _System Catalogs: `pg_cast`_: <https://www.postgresql.org/docs/current/catalog-pg-cast.html>

## 1. Role of `pg_cast`

The `pg_cast` system catalog stores data type conversion paths -- both built-in conversions and user-defined paths registered via `CREATE CAST`. Importantly, `pg_cast` does **not** enumerate every conversion PostgreSQL can perform; conversions deducible from generic rules are omitted. A notable exclusion is **automatic I/O conversion casts** (using a type's own input/output functions to convert to or from `text` or other string types), which are not explicitly materialized as rows in `pg_cast`.

## 2. Core Columns and References

| Column        | Type   | Reference     | Semantics                                                         |
| ------------- | ------ | ------------- | ----------------------------------------------------------------- |
| `oid`         | `oid`  | --            | Row identifier                                                    |
| `castsource`  | `oid`  | `pg_type.oid` | OID of the source data type                                       |
| `casttarget`  | `oid`  | `pg_type.oid` | OID of the target data type                                       |
| `castfunc`    | `oid`  | `pg_proc.oid` | OID of the conversion function, or `0` if no function is required |
| `castcontext` | `char` | --            | Contexts where the cast may be invoked (`e`, `a`, `i`)            |
| `castmethod`  | `char` | --            | Mechanism used to execute the cast (`f`, `i`, `b`)                |

## 3. Invocation Contexts (`castcontext`)

- **`e` (explicit)**: Invocable only via explicit `CAST(x AS T)` or `x::T` syntax.
- **`a` (assignment)**: Invocable implicitly when assigning to a target column (for example, `INSERT` or `UPDATE`), as well as explicitly.
- **`i` (implicit)**: Invocable implicitly in general expressions (operator and function resolution), as well as in assignments and explicit casts.

## 4. Execution Methods (`castmethod`)

- **`f` (function)**: Calls the function identified by `castfunc` (`pg_proc.oid`).
- **`i` (input/output)**: Performs conversion through the source type's output function and the target type's input function (`castfunc` is `0`).
- **`b` (binary-coercible)**: Source and target types share identical internal binary representation, so no runtime conversion function is needed (`castfunc` is `0`).

## 5. Type Modifier (`typmod`) Coercion Behavior

When coercing to a target type that carries a type modifier (such as `varchar(n)` or `numeric(p, s)`) and no single-step `pg_cast` entry handles both conversion and length/precision enforcement, PostgreSQL performs a **two-step coercion**: first converting between base data types, then applying the target type's length/modifier cast function.

## 6. Inspection Query Pattern

```sql
SELECT castsource::regtype AS src,
       casttarget::regtype AS dst,
       castfunc::regproc   AS fn,
       castcontext,
       castmethod
FROM pg_cast
ORDER BY src::text, dst::text;
```
