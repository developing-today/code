# Research Supplement: PostgreSQL `lo` Contrib Module (Large Object Maintenance)

- **Batch**: `21513-b353` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H466`-`H468`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: PostgreSQL Documentation, _F.23. lo -- manage large objects_ -- https://www.postgresql.org/docs/current/lo.html

## 1. The Orphaned Large Object Problem and `lo` Domain (H466)

PostgreSQL Large Objects (LOs) are stored out-of-line in the system catalog `pg_largeobject` / `pg_largeobject_metadata` and referenced from user tables via their `oid`. Because PostgreSQL core does not enforce foreign-key-like reference counting on bare `oid` columns, updating or deleting a row that stores a Large Object `oid` leaves the underlying Large Object behind as an **orphan** consuming disk space indefinitely unless cleaned up (e.g., via `vacuumlo`).

The `lo` contrib extension provides two primitives to automate lifecycle management:

1. **`lo` Domain Type**:
   - A domain over `oid` (`CREATE DOMAIN lo AS pg_catalog.oid;`) that distinguishes Large Object reference columns from ordinary system `oid` columns (needed by drivers such as ODBC/JDBC to identify LO columns cleanly).
2. **`lo_manage()` Trigger Function**:
   - A `BEFORE UPDATE OR DELETE FOR EACH ROW` trigger taking the target `lo` column name as its single argument:
     `CREATE TRIGGER t_raster BEFORE UPDATE OR DELETE ON image FOR EACH ROW EXECUTE FUNCTION lo_manage(raster);`
   - On `DELETE`, `lo_manage()` unlinks (`lo_unlink`) the referenced Large Object automatically.
   - On `UPDATE`, `lo_manage()` unlinks the old Large Object **only if** the column value actually changed (and was non-NULL), avoiding accidental deletion when unrelated columns are updated.

## 2. Limitations, `TRUNCATE`, and Shared-OID Caveats (H467)

PostgreSQL's `lo` module documents four critical operational caveats:

1. **No Multi-Reference Tracking (1:1 Ownership Assumption)**:
   - `lo_manage()` assumes each Large Object `oid` is referenced by **at most one row**. If two rows store the same `oid`, deleting or updating one row unlinks the Large Object and breaks the other row's reference.
2. **DDL / Bulk Bypass (`DROP TABLE`, `TRUNCATE`)**:
   - `DROP TABLE` and `TRUNCATE` do NOT fire row-level `BEFORE DELETE` triggers, so any Large Objects referenced by the dropped or truncated table become orphans (requiring `vacuumlo` for post-hoc cleanup).
3. **Transaction Rollback Safety**:
   - Because `lo_unlink()` executes inside the triggering transaction, rolling back the `UPDATE` or `DELETE` automatically restores the Large Object.
4. **Permissions**:
   - The role executing `UPDATE`/`DELETE` must hold `DELETE` / ownership privileges on the Large Object (or `lo_compat_privileges = on`), otherwise `lo_manage()` fails the statement with a permission error.

## 3. Spec-Gen Invariants and Test Targets (H468)

- **Comparison With `bytea`**: For payloads under ~1 GB that do not require streaming random-access reads/writes (`lo_lseek64`), `bytea` with TOAST avoids orphan management altogether.
- **Extension & Trigger Test Targets**:
  1. Verify `DELETE` on a table with `lo_manage(col)` removes the corresponding entry from `pg_largeobject_metadata`.
  2. Verify `UPDATE` changing an unrelated column leaves the Large Object intact, while `UPDATE` replacing `col` with a new `oid` (or `NULL`) unlinks the prior Large Object.
  3. Verify rolling back a `DELETE` that fired `lo_manage(col)` preserves the Large Object in `pg_largeobject_metadata`.
  4. Verify `TRUNCATE` does not invoke `lo_manage(col)` and leaves the Large Object orphaned until `vacuumlo` runs.
- **Primary Source**: PostgreSQL Documentation, *F.23. lo -- manage large objects* -- https://www.postgresql.org/docs/current/lo.html
