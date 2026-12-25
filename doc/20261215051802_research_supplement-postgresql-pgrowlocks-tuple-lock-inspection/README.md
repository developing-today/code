# PostgreSQL `pgrowlocks` Tuple-Level Row Lock Inspection

- **Track / Cells**: Track H (`H250`, `H251`, `H252`)
- **Batch**: `21513-b191` (`code-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Purpose and Access Controls

PostgreSQL stores row-level locks directly inside heap tuple headers (using transaction IDs and multixact IDs) rather than exclusively in the shared memory `pg_locks` table. The `pgrowlocks` contrib extension exposes `pgrowlocks(text) RETURNS SETOF record` to inspect active row locks for a single named relation.

- **Privilege model**: By default, execution is restricted to superusers, roles granted `pg_stat_scan_tables`, and users holding `SELECT` privileges on the target table.

## 2. Output Schema and Lock Mode Taxonomy

`pgrowlocks('table_name')` returns one row per currently locked heap tuple:

| Column       | Type        | Meaning                                                                                                        |
| ------------ | ----------- | -------------------------------------------------------------------------------------------------------------- |
| `locked_row` | `tid`       | Physical tuple identifier `(block, offset)` of the locked row                                                  |
| `locker`     | `xid`       | Transaction ID of the locker, or multixact ID when `multi` is true                                             |
| `multi`      | `boolean`   | `true` when multiple transactions concurrently hold locks via a multixact                                      |
| `xids`       | `xid[]`     | Array of locking transaction IDs (expanded for multixacts)                                                     |
| `modes`      | `text[]`    | Lock modes held: `For Key Share`, `For Share`, `For No Key Update`, `No Key Update`, `For Update`, or `Update` |
| `pids`       | `integer[]` | Backend process IDs corresponding to the locking transactions                                                  |

- Note on PostgreSQL 17+ mode naming: `Share` and `Key Share` labels were aligned to `For Share` and `For Key Share` for consistency with SQL `SELECT ... FOR ...` syntax.

## 3. Diagnostic Patterns and Operational Caveats

- **Joining locked tuples to row contents**: `pgrowlocks()` does not return user columns, but callers can join on system column `ctid`:
  `SELECT a.*, p.locker, p.modes, p.pids FROM accounts AS a JOIN pgrowlocks('accounts') AS p ON p.locked_row = a.ctid;`
- **Correlating with active sessions**: Unnesting `p.pids` and joining against `pg_stat_activity.pid` identifies the exact queries and sessions holding row locks during contention incidents.
- **Full-table scan and locking behavior**: `pgrowlocks()` acquires `AccessShareLock` on the target relation and scans heap tuples one by one. It blocks behind any active or queued `ACCESS EXCLUSIVE` lock (such as `ALTER TABLE`), can be expensive on very large tables, and does not provide an atomic snapshot across the entire table (locks may be acquired or released while the scan is in flight).

## 4. Primary Sources

- PostgreSQL Documentation (`F.32. pgrowlocks`): https://www.postgresql.org/docs/current/pgrowlocks.html
- PostgreSQL Documentation (`pg_locks` System View): https://www.postgresql.org/docs/current/view-pg-locks.html
- pgPedia `pgrowlocks` Change History: https://pgpedia.info/p/pgrowlocks.html
  | Column | Type | Meaning |
  | --- | --- | --- |
  | `locked_row` | `tid` | Physical tuple identifier `(block, offset)` of the locked row |
  | `locker` | `xid` | Transaction ID of the locker, or multixact ID when `multi` is true |
  | `multi` | `boolean` | `true` when multiple transactions concurrently hold locks via a multixact |
  | `xids` | `xid[]` | Array of locking transaction IDs (expanded for multixacts) |
  | `modes` | `text[]` | Lock modes held: `For Key Share`, `For Share`, `For No Key Update`, `No Key Update`, `For Update`, or `Update` |
  | `pids` | `integer[]` | Backend process IDs corresponding to the locking transactions |
