# Research Supplement: PostgreSQL `pg_catalog.pg_enum` System Catalog

- Batch: `21513-b558` (Track H, items `H739-H741`)
- Tracking: `Refs #21513`, `Refs #18437`, `Refs #20785`
- Primary Source:
  - PostgreSQL Current Documentation, Section 52.20 (`pg_enum`): `https://www.postgresql.org/docs/current/catalog-pg-enum.html`

## 1. Purpose and Internal Representation

`pg_catalog.pg_enum` stores the ordered member values and textual labels for every user-defined enumerated (`CREATE TYPE ... AS ENUM`) type in a PostgreSQL database. On disk and in tuples, PostgreSQL stores an enum value as the 4-byte `oid` of its corresponding row in `pg_enum`, rather than repeating the label text in every row.

## 2. Schema Definition

| Column          | Type     | Reference / Semantics                                                      |
| --------------- | -------- | -------------------------------------------------------------------------- |
| `oid`           | `oid`    | Row identifier (and the internal on-disk representation of the enum value) |
| `enumtypid`     | `oid`    | OID of the owning `pg_type` entry (references `pg_type.oid`)               |
| `enumsortorder` | `float4` | Sort position of this enum value within its enum type                      |
| `enumlabel`     | `name`   | Textual label for this enum value                                          |

## 3. Even-OID Fast-Path Ordering and `enumsortorder`

PostgreSQL uses a two-tier ordering optimization for `pg_enum` rows:

- **Even-OID Fast Path**: OIDs assigned to `pg_enum` rows at `CREATE TYPE` time follow a special invariant -- **even-numbered OIDs** are guaranteed to be ordered identically to the enum type's sort order, allowing comparison operators (`<`, `>`, `ORDER BY`) to compare OIDs directly without consulting `pg_enum` when both operands have even OIDs.
- **Fractional / Negative `enumsortorder` on `ALTER TYPE ... ADD VALUE`**: When an enum type is initially created, its members receive integer positions `1..n`. Members inserted later via `ALTER TYPE ... ADD VALUE ... BEFORE / AFTER` may be assigned **negative or fractional** `float4` values of `enumsortorder` (and odd OIDs when inserted out of OID order), falling back to `enumsortorder` comparison while avoiding full table rewrites. The sole invariant is that `enumsortorder` values are strictly ordered and unique within each `enumtypid`.

## 4. Operational and Migration Considerations

- **Non-Trivial Value Removal**: Because enum values are stored by `pg_enum.oid` across tables and indexes, PostgreSQL supports `ALTER TYPE ... ADD VALUE` and `RENAME VALUE`, but does not provide a direct `DROP VALUE` command without recreating or migrating dependent columns.
- **Catalog Introspection**: Introspection tools should always sort enum labels by `ORDER BY enumsortorder` (never by `oid` or `enumlabel`) to reflect the exact SQL ordering semantics after `BEFORE`/`AFTER` insertions.

## 5. Engineering Relevance for `developing-today/code`

- **Schema Migration Safety**: In PostgreSQL-backed services, prefer lookup tables with foreign keys when enum sets require frequent deletion/reordering, and reserve `CREATE TYPE ... AS ENUM` for append-mostly domain states where compact 4-byte OID storage and `pg_enum` introspection are advantageous.
