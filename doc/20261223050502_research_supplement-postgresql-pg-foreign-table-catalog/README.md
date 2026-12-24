# Research Supplement: PostgreSQL System Catalog -- `pg_foreign_table`

- **Track / Cells**: Track H (`H754-H756`)
- **Batch**: `21513-b569` (`code-producer-seat`)
- **References**: Refs #21513, Refs #18437, Refs #20785
- **Primary Source**:
  - [PostgreSQL Documentation: `pg_foreign_table`](https://www.postgresql.org/docs/current/catalog-pg-foreign-table.html)

## 1. Purpose and Relationship to `pg_class`

The `pg_foreign_table` system catalog stores auxiliary metadata specific to foreign tables. Like regular tables, every foreign table is primarily represented by a row in `pg_class` (with `relkind = 'f'`), while `pg_foreign_table` holds only the attributes that apply exclusively to foreign tables and not to other relation kinds.

## 2. Catalog Schema (`pg_foreign_table` Columns)

| Column      | Type     | References              | Description                                                  |
| ----------- | -------- | ----------------------- | ------------------------------------------------------------ |
| `ftrelid`   | `oid`    | `pg_class.oid`          | OID of the `pg_class` entry representing this foreign table. |
| `ftserver`  | `oid`    | `pg_foreign_server.oid` | OID of the foreign server backing this foreign table.        |
| `ftoptions` | `text[]` | --                      | Foreign table options stored as `"keyword=value"` strings.   |

## 3. Catalog Join Chain and Inspection Patterns

To inspect a foreign table's full SQL/MED binding without querying the remote data source, join:

1. `pg_catalog.pg_class` (`relkind = 'f'`) on `c.oid = ft.ftrelid`
2. `pg_catalog.pg_foreign_table` (`ft`) on `ft.ftserver = s.oid`
3. `pg_catalog.pg_foreign_server` (`s`) on `s.srvfdw = fdw.oid`
4. `pg_catalog.pg_foreign_data_wrapper` (`fdw`)

This catalog-only join exposes the relation name, namespace, owning server, wrapper, and `"keyword=value"` option keys from `ftoptions` and `srvoptions` safely without triggering remote network I/O.

## 4. Operational Caveats

- **Local size metrics are not remote size**: A foreign table is a local catalog definition backed by an FDW; rows are not stored locally in PostgreSQL heap files. Local `pg_total_relation_size()` returns zero bytes, and `pg_class.reltuples` may be stale or absent depending on FDW-specific `ANALYZE` behavior. Tooling must never infer that a foreign table is empty based on local storage size.
- **Option sensitivity**: Because `ftoptions` is an opaque `text[]` array of `"keyword=value"` pairs interpreted by the specific FDW validator, automated schema explorers should parse option names carefully and avoid blindly logging option values if custom wrappers store sensitive parameters.
