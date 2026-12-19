# PostgreSQL `pg_dump`: Directory Format, Parallel Jobs, and Synchronized Snapshots

- **Batch**: `21513-b294` (`Track H`, cells `H388`-`H390`)
- **Primary Source**:
  - [PostgreSQL Documentation: pg_dump](https://www.postgresql.org/docs/current/app-pgdump.html)

## 1. Directory Format (`-Fd`) & Parallel Dumping (`-j`) (H388)

`pg_dump` produces a logically consistent backup of a single PostgreSQL database even while concurrent transactions read and write data:

- **Directory archive layout**: `-F d` (`--format=directory`) writes a directory containing a `toc.dat` table-of-contents file plus one compressed file per table/blob, enabling selective and parallel restoration via `pg_restore`.
- **Parallel worker jobs (`-j njobs`)**: Only directory format supports parallel `pg_dump` execution. The leader connection dumps schema metadata while `njobs` worker connections dump table data concurrently.

## 2. Synchronized Snapshots & Consistency Guarantees (H389)

- **Cross-worker consistency**: To guarantee that every parallel worker sees the exact same database state, the leader exports a synchronized transaction snapshot (`SET TRANSACTION SNAPSHOT`) that all worker sessions import before reading tables.
- **External snapshot reuse (`--snapshot=snapshotname`)**: Operators can pass an already-exported snapshot identifier (e.g., from a logical replication slot creation or coordinated multi-database backup transaction) so `pg_dump` aligns with an external point-in-time boundary.
- **Locking caveat**: `pg_dump` acquires `ACCESS SHARE` locks on dumped tables; concurrent DDL requiring `ACCESS EXCLUSIVE` locks (such as `ALTER TABLE` or `TRUNCATE`) will block behind the dump and can queue subsequent queries behind the waiting DDL.

## 3. Section Splitting & Operational Controls (H390)

- **Sectioned dumps (`--section`)**: `pg_dump` can emit `pre-data` (table definitions, types, schemas), `data` (table rows and large objects), and `post-data` (indexes, constraints, triggers) separately to optimize migration pipelines and minimize index-maintenance overhead during bulk loads.
- **Version compatibility**: Always run `pg_dump` from the target (newer) PostgreSQL major version when migrating upward, while verifying restore behavior in staging before cutover.
- **Engineering takeaways for `developing-today/code`**:
  - Prefer `-Fd -j <N>` with `pg_restore -j <N>` for large logical exports/imports, and schedule around heavy DDL windows to avoid `ACCESS EXCLUSIVE` lock queues.
  - Pair `--snapshot` with logical replication slot initialization when bootstrapping zero-downtime logical replicas.

Refs #21513
Refs #18437
Refs #20785
