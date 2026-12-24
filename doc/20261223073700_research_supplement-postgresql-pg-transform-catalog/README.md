# PostgreSQL System Catalog: `pg_transform` (Data Type to Procedural Language Conversions)

- **Batch**: `21513-b586` (`Track H`, cells `H775-H777`)
- **Primary References**:
  - PostgreSQL Documentation (`52.57. pg_transform`): `https://www.postgresql.org/docs/current/catalog-pg-transform.html`
  - PostgreSQL Documentation (`52.1. System Catalogs Overview`): `https://www.postgresql.org/docs/current/catalogs-overview.html`

## Scope and Purpose

The `pg_transform` system catalog stores **transforms** registered via `CREATE TRANSFORM`, which adapt PostgreSQL SQL data types to native representations in procedural languages (such as PL/Python or PL/Perl). Rather than passing complex SQL types (e.g., `hstore` or `jsonb`) as raw text strings across the SQL/PL boundary, a transform registers dedicated conversion functions for both input parameters and return values.

## Catalog Schema (`pg_transform`)

| Column       | Type      | References        | Semantics                                                                                                                                                                  |
| ------------ | --------- | ----------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `oid`        | `oid`     | --                | Row identifier for the transform entry.                                                                                                                                    |
| `trftype`    | `oid`     | `pg_type.oid`     | OID of the SQL data type that this transform adapts.                                                                                                                       |
| `trflang`    | `oid`     | `pg_language.oid` | OID of the procedural language that this transform targets.                                                                                                                |
| `trffromsql` | `regproc` | `pg_proc.oid`     | Function invoked to convert the SQL data type into the procedural language representation on input (e.g., function parameters). `0` indicates default conversion behavior. |
| `trftosql`   | `regproc` | `pg_proc.oid`     | Function invoked to convert a procedural language value back into the SQL data type on output (e.g., function return values). `0` indicates default conversion behavior.   |

## Behavioral Rules and Operational Notes

1. **Unidirectional or Bidirectional Adaptation**: Either `trffromsql` or `trftosql` may be stored as `0` (`InvalidOid`) when a transform only overrides one direction of the SQL/PL boundary and leaves the opposite direction to the procedural language's default text-based conversion.
2. **Per-Type, Per-Language Binding**: Transforms are keyed by the `(trftype, trflang)` pair so each procedural language can supply its own idiomatic mapping for a given PostgreSQL type without altering the type's core SQL semantics.
3. **Function Activation**: Registering a row in `pg_transform` makes the transform available to functions written in `trflang` that opt in via `CREATE FUNCTION ... TRANSFORM FOR TYPE ...`, ensuring backward compatibility for existing functions that expect the default representation.
4. **Dependency Tracking**: Because `trftype`, `trflang`, `trffromsql`, and `trftosql` reference `pg_type`, `pg_language`, and `pg_proc`, dropping an underlying type, language, or conversion function is mediated by `pg_depend` constraints.
