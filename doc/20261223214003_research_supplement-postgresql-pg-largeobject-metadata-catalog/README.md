# PostgreSQL System Catalog: `pg_largeobject_metadata`

- **Programme**: `developing-today/code #20785` (Spec-gen producer programme)
- **Workstream**: `developing-today/code #21513` (`Refs #21513`, `Refs #18437`)
- **Track / Cells**: Track H (`H796-H798`)
- **Batch**: `21513-b602` (`offset-producer-seat`)

## 1. Catalog Role & Split-Catalog Design

Added in PostgreSQL 9.0, `pg_largeobject_metadata` stores ownership and access-control metadata for every Large Object (LO) in the database, decoupled from the chunked binary payload pages stored in `pg_largeobject` (`loid`, `pageno`, `data`). Every created Large Object immediately receives a row in `pg_largeobject_metadata` even when zero bytes have been written (and thus no rows yet exist in `pg_largeobject`).

## 2. Schema Definition & Column Semantics

| Column     | Type        | Reference           | Semantics                                                                                            |
| ---------- | ----------- | ------------------- | ---------------------------------------------------------------------------------------------------- |
| `oid`      | `oid`       | Row identifier      | Unique OID identifying the Large Object (`loid` in `pg_largeobject`).                                |
| `lomowner` | `oid`       | `pg_authid.oid`     | OID of the role owning the Large Object (updated via `ALTER LARGE OBJECT ... OWNER TO`).             |
| `lomacl`   | `aclitem[]` | Access Control List | Explicit read/write privilege entries for the Large Object (variable-length `CATALOG_VARLEN` field). |

## 3. Lifecycle & Access Invariants

1. **Transaction-Scoped Descriptors**: Large Object reads and writes (`lo_open`, `lo_read`, `lo_write`, `lo_lseek` / `lo_lseek64` for objects exceeding 2 GB, up to 4 TB total size, `lo_close`) execute inside an explicit transaction block and enforce `lomowner` / `lomacl` permissions.
2. **Deletion & Orphan Prevention**: `lo_unlink(oid)` removes both the metadata entry in `pg_largeobject_metadata` and all associated data pages in `pg_largeobject`; because `oid` references in user tables are not automatically foreign-key-enforced, orphaned metadata rows accumulate unless cleaned up via triggers or `vacuumlo`.

## 4. Primary References

- PostgreSQL Documentation (Section 52.31 `pg_largeobject_metadata`): https://www.postgresql.org/docs/current/catalog-pg-largeobject-metadata.html
- PostgreSQL Source (`pg_largeobject_metadata.h`): https://doxygen.postgresql.org/pg__largeobject__metadata_8h.html
- pgPedia `pg_largeobject_metadata` Reference: https://pgpedia.info/p/pg_largeobject_metadata.html
