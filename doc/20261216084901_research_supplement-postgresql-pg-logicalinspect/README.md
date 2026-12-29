# PostgreSQL `contrib/pg_logicalinspect`: Logical Decoding Snapshot Inspection

- **Batch**: `21513-b243` (`offset-producer-seat`)
- **Track / Cells**: Track H (`H319`-`H321`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Producer-complete, statically audited (`compiled_by_producer: false`)

## 1. Purpose and Privilege Model

Introduced in PostgreSQL 18, `contrib/pg_logicalinspect` provides SQL functions for inspecting serialized logical decoding snapshots stored under `$PGDATA/pg_logical/snapshots/` on a running cluster. Unlike `pg_walinspect` (which inspects raw WAL records), `pg_logicalinspect` decodes the on-disk snapshot files produced by PostgreSQL's `SnapBuild` machinery when logical replication slots establish consistent decoding points.

- **Default access control**: Restricted to superusers and members of the `pg_read_server_files` predefined role. Superusers may explicitly `GRANT EXECUTE` to diagnostic roles when needed.
- **Discovery pairing**: Operators pair `pg_logicalinspect` with `pg_ls_logicalsnapdir()` to enumerate existing `.snap` files in `pg_logical/snapshots/` before inspecting them.

## 2. SQL Functions and Output Schema

| Function                                      | Arguments                                    | Key Output Fields                                                                                       | Purpose                                                                                                                     |
| --------------------------------------------- | -------------------------------------------- | ------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------- |
| `pg_get_logical_snapshot_meta(filename text)` | Snapshot filename in `pg_logical/snapshots/` | `magic` (integer), `checksum` (integer), `version` (integer)                                            | Validates snapshot file header metadata, format version (e.g., version 6), and on-disk checksum integrity.                  |
| `pg_get_logical_snapshot_info(filename text)` | Snapshot filename in `pg_logical/snapshots/` | `state`, `xmin`, `xmax`, `building_full_snapshot`, `in_slot_creation`, `committed_xip`, `catchange_xip` | Exposes `SnapBuild` state, transaction ID boundaries, slot-creation flags, and committed/catalog-change transaction arrays. |

Both functions raise an error if `filename` does not match a valid serialized snapshot file in `pg_logical/snapshots/`.

```sql
CREATE EXTENSION pg_logicalinspect;

SELECT f.name, m.version, m.checksum, i.xmin, i.xmax
FROM pg_ls_logicalsnapdir() AS f
CROSS JOIN LATERAL pg_get_logical_snapshot_meta(f.name) AS m
CROSS JOIN LATERAL pg_get_logical_snapshot_info(f.name) AS i;
```

## 3. Operational Diagnostics

1. **Stalled logical slot creation or lag**: Inspecting `xmin`, `xmax`, and `in_slot_creation` reveals whether a long-running transaction or open catalog-modifying transaction is holding back snapshot assembly and preventing WAL recycling.
2. **Post-crash integrity verification**: Calling `pg_get_logical_snapshot_meta` across `pg_ls_logicalsnapdir()` confirms header magic and checksum integrity after unclean shutdowns or storage incidents.
3. **Snapshot accumulation monitoring**: Serialized `.snap` files can accumulate under `pg_logical/snapshots/` when inactive or lagging slots retain old LSN horizons; cross-checking with `pg_replication_slots` and `pg_stat_replication` isolates the retaining slot.

## 4. Sources

- PostgreSQL Documentation -- `pg_logicalinspect`: https://www.postgresql.org/docs/current/pglogicalinspect.html
- PostgreSQL Source Code Globals (`pg_logicalinspect.c`): https://doxygen.postgresql.org/globals_func_p.html
  | Function | Arguments | Key Output Fields | Purpose |
  | --- | --- | --- | --- |
  | `pg_get_logical_snapshot_meta(filename text)` | Snapshot filename in `pg_logical/snapshots/` | `magic` (integer), `checksum` (integer), `version` (integer) | Validates snapshot file header metadata, format version (e.g., version 6), and on-disk checksum integrity. |
