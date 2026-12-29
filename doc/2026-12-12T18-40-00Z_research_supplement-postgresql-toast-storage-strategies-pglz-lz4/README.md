# Track H Supplement (H94-H96): PostgreSQL TOAST Storage Strategies (PLAIN, EXTENDED, EXTERNAL, MAIN) & pglz vs lz4

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track H (Databases, Storage Engines & SQL) -- `H94`, `H95`, `H96`
- **Created**: 2026-12-12T18:40:00Z

## 1. Scope & Motivation

PostgreSQL uses fixed-size heap pages (8 KiB by default) and forbids tuples
from spanning multiple pages. To store large variable-length (`varlena`)
values such as `TEXT`, `VARCHAR`, `BYTEA`, and `JSONB`, PostgreSQL employs
TOAST (The Oversized-Attribute Storage Technique), which transparently
compresses and/or moves large field values out-of-line into a dedicated
auxiliary TOAST table referenced by an inline pointer.

## 2. TOAST Storage Strategies (`H94`)

| Strategy       | Compression           | Out-of-Line Storage           | Typical Use Case                                                                                                                                    |
| -------------- | --------------------- | ----------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------- |
| **`PLAIN`**    | Forbidden             | Forbidden                     | Fixed-width types (e.g., `integer`); prevents any TOASTing                                                                                          |
| **`EXTENDED`** | Allowed (tried first) | Allowed (if still too large)  | Default for most TOASTable types (`TEXT`, `JSONB`, `BYTEA`)                                                                                         |
| **`EXTERNAL`** | Forbidden             | Allowed                       | Already-compressed binary payloads (JPEG, gzip, Parquet) or workloads doing frequent `substring()` slice reads without decompressing the full datum |
| **`MAIN`**     | Allowed               | Allowed only as a last resort | Keeps compressed values inline on the main heap page whenever possible to avoid extra TOAST-table I/O                                               |

- **Self-Describing `varlena` Headers**: Each stored datum records its own
  storage state and compression algorithm, so changing a column's strategy via
  `ALTER TABLE ... ALTER COLUMN ... SET STORAGE EXTERNAL` affects only future
  inserts and updates without rewriting existing rows.

## 3. Compression Algorithms: `pglz` vs `lz4` (`H95`)

- **`pglz` (Legacy Built-In)**: Always available with no external library
  dependency, but slower on both compression and decompression. `pglz` discards
  compression unless it achieves at least a 25% size reduction.
- **`lz4` (High-Throughput Alternative)**: Requires PostgreSQL built with
  `--with-lz4`. `lz4` offers substantially faster compression/decompression
  with lower CPU overhead and accepts any size reduction rather than enforcing
  `pglz`'s 25% floor.
- **Configuration Scope**: Controlled cluster- or session-wide via
  `default_toast_compression` (`pglz` or `lz4`) or per-column via
  `CREATE TABLE ... (col TEXT COMPRESSION lz4)` / `ALTER TABLE ... ALTER COLUMN ... SET COMPRESSION lz4`.
  PostgreSQL 19 shifts the default `default_toast_compression` from `pglz` to
  `lz4` when built with LZ4 support.

## 4. Operational Best Practices (`H96`)

- **Avoid Double Compression**: Set `STORAGE EXTERNAL` on `BYTEA` columns
  holding pre-compressed media or archives so PostgreSQL does not waste CPU
  attempting `pglz`/`lz4` compression on incompressible bytes.
- **Fast Substring / Slice Access**: `EXTERNAL` allows PostgreSQL to fetch only
  the specific TOAST chunks intersecting a `substring()` offset/length range
  without reading or decompressing the entire oversized value.
- **Table Rewrite Needed for Backfill**: Because `SET STORAGE` and
  `SET COMPRESSION` only govern newly written tuples, existing rows retain
  their original TOAST format until updated or rewritten (e.g., `VACUUM FULL`
  or logical migration).

## 5. Primary References

- PostgreSQL Documentation -- `CREATE TABLE` (`STORAGE` and `COMPRESSION` clauses):
  https://www.postgresql.org/docs/current/sql-createtable.html
- Crunchy Data -- Postgres 19 Compression: From pglz to lz4:
  https://www.crunchydata.com/blog/postgres-19-compression-from-pglz-to-lz4
  | Strategy | Compression | Out-of-Line Storage | Typical Use Case |
  | --- | --- | --- | --- |
  | **`PLAIN`** | Forbidden | Forbidden | Fixed-width types (e.g., `integer`); prevents any TOASTing |
  | **`EXTENDED`** | Allowed (tried first) | Allowed (if still too large) | Default for most TOASTable types (`TEXT`, `JSONB`, `BYTEA`) |
  | **`EXTERNAL`** | Forbidden | Allowed | Already-compressed binary payloads (JPEG, gzip, Parquet) or workloads doing frequent `substring()` slice reads without decompressing the full datum |
  | **`MAIN`** | Allowed | Allowed only as a last resort | Keeps compressed values inline on the main heap page whenever possible to avoid extra TOAST-table I/O |
