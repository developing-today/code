# PostgreSQL `oid2name` Utility

Refs #21513, #18437, #20785

## Primary Source

- [PostgreSQL Documentation: `oid2name`](https://www.postgresql.org/docs/current/oid2name.html)

## Purpose & Operational Preconditions

`oid2name` is a PostgreSQL `contrib` client utility that maps between on-disk storage files (filenodes), catalog OIDs, table/index names, databases, and tablespaces.

- **OID vs. filenode distinction**: A relation's catalog OID and its on-disk `relfilenode` are distinct values (operations like `VACUUM FULL`, `CLUSTER`, or `REINDEX` rewrite the filenode while keeping the OID).
- **Live catalog requirement**: `oid2name` connects to a running PostgreSQL server and queries non-corrupt system catalogs; it cannot be used as an offline forensic tool on a dead or catastrophically corrupted cluster.

## Selection Modes & Core Options

- **Database listing (default)**: Invoking `oid2name` with neither `-d` nor `-s` lists database OIDs.
- **Tablespace listing**: `-s` / `--tablespaces` lists tablespace OIDs.
- **Relation listing within a database (`-d` / `--dbname`)**:
  - `-f filenode` / `--filenode=filenode`: resolve a specific on-disk filenode to its relation name.
  - `-o oid` / `--oid=oid`: resolve a specific catalog OID.
  - `-t pattern` / `--table=pattern`: match relation names using a SQL `LIKE` pattern (e.g., `foo%`).
  - Omitting `-f`, `-o`, and `-t` while supplying `-d` lists all user tables in that database.
- **Output & scope modifiers**:
  - `-i` / `--indexes`: include indexes and sequences.
  - `-S` / `--system-objects`: include system objects (`pg_catalog`, `pg_toast`, `information_schema`).
  - `-x` / `--extended`: display extended metadata (tablespace name, schema name, OID, and file path).
  - `-q` / `--quiet`: omit column headers for shell scripting.

## Connection Parameters & Environment

Accepts standard `libpq` connection flags (`-d`/`--dbname`, `-h`/`--host`, `-p`/`--port`, `-U`/`--username`; `-H` is deprecated since PostgreSQL 12) and honors standard `libpq` environment variables (`PGHOST`, `PGPORT`, `PGUSER`, plus `PG_COLOR` set to `always`, `auto`, or `never`).
