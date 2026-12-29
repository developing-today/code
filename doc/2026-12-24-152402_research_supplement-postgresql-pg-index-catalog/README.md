# PostgreSQL System Catalog: pg_index Lifecycle Flags and Key Metadata

- Track / Matrix Cells: Track G (G856-G858)
- Batch: 21513-b648 (offset-producer-seat)
- References: Refs #21513, Refs #18437, Refs #20785
- Primary Source: https://www.postgresql.org/docs/current/catalog-pg-index.html (PostgreSQL Documentation, Section 52.26)

## Scope and Relation Links

The `pg_index` system catalog stores index-specific metadata complementing `pg_class`. Each row maps an index (`indexrelid`, referencing `pg_class.oid`) to its parent table (`indrelid`, referencing `pg_class.oid`).

## Attribute Structure and Key vs. Included Columns

- `indnatts` vs. `indnkeyatts`: `indnatts` records the total number of attributes in the index (matching `pg_class.relnatts`), including both key columns and non-key `INCLUDE` columns; `indnkeyatts` counts only key columns participating in index semantics.
- `indkey`: an `int2vector` of `indnatts` table column numbers (`pg_attribute.attnum`), with key columns ordered before included columns. A `0` entry denotes an expression attribute whose `nodeToString()` tree appears in `indexprs`.
- `indcollation`, `indclass`, and `indoption`: per-key-column vectors (`indnkeyatts` entries) specifying collation OIDs (0 for non-collatable types), operator class OIDs (`pg_opclass`), and access-method-specific flag bits.
- `indpred`: `pg_node_tree` storing the predicate for a partial index, or `NULL` for a full-table index.

## Constraint and Concurrent Lifecycle Flags

- Constraint flags: `indisunique`, `indnullsnotdistinct` (when `true` on a unique index, nulls are treated as equal so at most one null is permitted), `indisprimary`, `indisexclusion`, `indimmediate`, `indisclustered`, and `indisreplident` (`ALTER TABLE ... REPLICA IDENTITY USING INDEX`).
- Operational lifecycle flags during concurrent builds and drops:
  - `indisready`: when `false`, `INSERT`/`UPDATE` operations ignore the index.
  - `indisvalid`: when `false`, the index may be incomplete (still maintained by writes, but unsafe for query planning or uniqueness guarantees).
  - `indislive`: when `false`, the index is in the process of being dropped and must be ignored for all purposes including HOT-safety checks.
  - `indcheckxmin`: when `true`, queries must wait until the `pg_index` row's `xmin` precedes their `TransactionXmin` horizon to avoid visibility anomalies from broken HOT chains.

## Relevance to Storage and Migration Safety

- Schema health checks and concurrent index pipelines should inspect `indisvalid`, `indisready`, and `indislive` in `pg_index` to detect failed `CREATE INDEX CONCURRENTLY` remnants before dropping old indexes or assuming uniqueness enforcement.
