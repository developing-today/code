# PostgreSQL System Catalog: `pg_conversion` (Encoding Conversion Functions)

- **Batch**: `21513-b551` (`code-producer-seat`, Track H: `H730-H732`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Source

This supplement documents the schema and encoding-resolution semantics of the PostgreSQL `pg_conversion` system catalog, grounded in:

- PostgreSQL Documentation, _System Catalog `pg_conversion`_: `https://www.postgresql.org/docs/current/catalog-pg-conversion.html`.

## Catalog Purpose

- `pg_conversion` registers character-set encoding conversion functions available to the server (both built-in conversions and user-defined conversions created via `CREATE CONVERSION`).
- Each row maps a `(source encoding, destination encoding)` pair to a conversion procedure (`conproc`) within a schema namespace (`connamespace`).

## Schema (`pg_conversion` Columns)

| Column           | Type                                  | Semantics                                                                                                   |
| ---------------- | ------------------------------------- | ----------------------------------------------------------------------------------------------------------- |
| `oid`            | `oid`                                 | Row identifier.                                                                                             |
| `conname`        | `name`                                | Conversion name (unique within its containing namespace).                                                   |
| `connamespace`   | `oid` (references `pg_namespace.oid`) | OID of the schema namespace containing this conversion.                                                     |
| `conowner`       | `oid` (references `pg_authid.oid`)    | Role OID of the conversion owner.                                                                           |
| `conforencoding` | `int4`                                | Numeric source encoding ID (translatable to a name via `pg_encoding_to_char()`).                            |
| `contoencoding`  | `int4`                                | Numeric destination encoding ID (translatable via `pg_encoding_to_char()`).                                 |
| `conproc`        | `regproc` (references `pg_proc.oid`)  | Conversion function invoked to translate bytes between encodings.                                           |
| `condefault`     | `bool`                                | `true` if this conversion is the default conversion for its source/destination encoding pair in its schema. |

## Practical Introspection Notes

- Because `conforencoding` and `contoencoding` store internal integer IDs, diagnostic queries should wrap them with `pg_encoding_to_char(conforencoding)` and `pg_encoding_to_char(contoencoding)` for portable output.
- Default client-to-server encoding translation resolves against rows with `condefault = true` along the active `search_path`.
