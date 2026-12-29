# PostgreSQL System Catalog: `pg_am` (Relation Access Methods)

- **Batch**: `21513-b549` (`code-producer-seat`, Track H: `H727-H729`)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Status**: Additive docs-only research supplement (`compiled_by_producer: false`)

## Scope and Primary Source

This supplement documents the schema, handler indirection model, and SQL introspection boundary of the PostgreSQL `pg_am` system catalog, grounded in:

- PostgreSQL Documentation, _System Catalog `pg_am`_: `https://www.postgresql.org/docs/current/catalog-pg-am.html`.

## Catalog Purpose

- `pg_am` stores metadata about relation access methods supported by the PostgreSQL instance, with one row per registered access method.
- Currently, only **tables** (including materialized views) and **indexes** have access methods in PostgreSQL.
- Detailed C-level requirements for implementing table and index access methods are specified in the Table Access Method Interface and Index Access Method Interface chapters of the PostgreSQL manual.

## Schema (`pg_am` Columns)

| Column      | Type                                 | Semantics                                                                                                               |
| ----------- | ------------------------------------ | ----------------------------------------------------------------------------------------------------------------------- |
| `oid`       | `oid`                                | Row identifier for the access method.                                                                                   |
| `amname`    | `name`                               | Human-readable name of the access method (e.g., `heap`, `btree`, `hash`, `gist`, `gin`, `brin`).                        |
| `amhandler` | `regproc` (references `pg_proc.oid`) | OID of the handler function responsible for returning the access method's C callback structure and capability metadata. |
| `amtype`    | `char`                               | Access method kind: `t` = table (including materialized views), `i` = index.                                            |

## Capability Introspection Boundary

- Historically, index access method capability flags were exposed directly as columns on `pg_am`; in modern PostgreSQL, that capability data lives at the C handler level (`amhandler`) rather than as catalog columns.
- To allow SQL queries to inspect index access method capabilities without direct C access, PostgreSQL provides SQL-callable inspection functions such as `pg_index_column_has_property()` and related index property functions.
