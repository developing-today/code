# Research Supplement: PostgreSQL System Catalog -- `pg_trigger`

- **Batch / Cells**: `21513-b637` (Track H: `H841-H843`)
- **Primary Source**: PostgreSQL Documentation, _System Catalogs: `pg_trigger`_ -- https://www.postgresql.org/docs/current/catalog-pg-trigger.html
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Role and Catalog Invariants

The database-specific catalog `pg_trigger` stores all user-defined and internally generated triggers attached to tables and views (created via `CREATE TRIGGER` or constraint enforcement).

- **Catalog invariant**: `pg_class.relhastriggers` MUST be `true` whenever a relation has one or more entries in `pg_trigger`.
- **Uniqueness**: `tgname` must be unique among triggers on the same relation (`tgrelid`).

## 2. Core Column Reference

| Column                            | Type             | Semantics                                                                                                                                                                           |
| :-------------------------------- | :--------------- | :---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `tgrelid`                         | `oid`            | Target relation (`pg_class.oid`) on which the trigger fires.                                                                                                                        |
| `tgparentid`                      | `oid`            | Parent trigger (`pg_trigger.oid`) when cloned onto a partition during `CREATE TABLE ... PARTITION OF` or `ATTACH PARTITION`; `0` if not a clone.                                    |
| `tgname`                          | `name`           | Trigger name (unique per `tgrelid`).                                                                                                                                                |
| `tgfoid`                          | `oid`            | Trigger function (`pg_proc.oid`) invoked on firing.                                                                                                                                 |
| `tgtype`                          | `int2`           | Bitmask encoding timing (`BEFORE`/`AFTER`/`INSTEAD OF`), granularity (`ROW`/`STATEMENT`), and events (`INSERT`/`DELETE`/`UPDATE`/`TRUNCATE`).                                       |
| `tgenabled`                       | `char`           | Firing mode under `session_replication_role`: `'O'` (origin/local), `'D'` (disabled), `'R'` (replica), `'A'` (always).                                                              |
| `tgisinternal`                    | `bool`           | `true` for internally generated triggers (typically enforcing a `pg_constraint` entry).                                                                                             |
| `tgconstrrelid`                   | `oid`            | Referenced table (`pg_class.oid`) for referential-integrity constraint triggers; `0` otherwise.                                                                                     |
| `tgconstrindid`                   | `oid`            | Supporting index (`pg_class.oid`) for unique, primary key, foreign key, or exclusion constraints; `0` otherwise.                                                                    |
| `tgconstraint`                    | `oid`            | Associated `pg_constraint.oid`; `0` if not a constraint trigger.                                                                                                                    |
| `tgdeferrable` / `tginitdeferred` | `bool`           | Deferrability and initial deferred state of a constraint trigger. Note: a deferrable foreign-key constraint may still own a mix of deferrable and non-deferrable internal triggers. |
| `tgnargs` / `tgargs`              | `int2` / `bytea` | Count and NULL-terminated bytea-encoded argument strings passed to the trigger function.                                                                                            |
| `tgattr`                          | `int2vector`     | Column numbers (`pg_attribute.attnum`) for column-specific `UPDATE OF` triggers (empty array otherwise). Other event bits in `tgtype` remain table-wide regardless of `tgattr`.     |
| `tgqual`                          | `pg_node_tree`   | Serialized `nodeToString()` expression tree for the trigger's `WHEN` condition (`NULL` if omitted).                                                                                 |
| `tgoldtable` / `tgnewtable`       | `name`           | Transition relation names from `REFERENCING OLD TABLE` / `NEW TABLE` (`NULL` if omitted).                                                                                           |

## 3. Diagnostic Queries and Operational Notes

- **Filtering user triggers**: Exclude internal FK/constraint triggers with `WHERE NOT tgisinternal`.
- **Logical replication behavior**: Triggers with `tgenabled = 'O'` do not fire on logical-replication subscribers running in `replica` mode; use `ALTER TABLE ... ENABLE ALWAYS TRIGGER` (`'A'`) or `ENABLE REPLICA TRIGGER` (`'R'`) when subscriber-side execution is required.
- **Partitioned tables**: Inspect `tgparentid` to trace inherited triggers across partition hierarchies and avoid dropping child clones independently of their parent definition.
