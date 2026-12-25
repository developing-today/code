# Research Supplement: PostgreSQL `pg_backend_memory_contexts` System View

- **Batch**: `21513-b387` (Track H, cells `H511-H513`)
- **Primary Source**: PostgreSQL Documentation, Section 53.5 `pg_backend_memory_contexts` (<https://www.postgresql.org/docs/current/view-pg-backend-memory-contexts.html>)
- **Related Reference**: PostgreSQL System Views Overview, Section 53.1 (<https://www.postgresql.org/docs/current/views-overview.html>)

## 1. Purpose and Scope

`pg_backend_memory_contexts` is a read-only PostgreSQL system view that reports every memory context owned by the server backend process attached to the current session, emitting one row per memory context. It enables live per-session memory diagnostics without attaching an external debugger or dumping server logs.

## 2. Schema and Column Semantics

Each row exposes ten columns describing the context's identity, tree placement, and byte/block accounting:

| Column          | Type     | Semantics                                                                                                               |
| --------------- | -------- | ----------------------------------------------------------------------------------------------------------------------- |
| `name`          | `text`   | Name of the memory context (e.g., `TopMemoryContext`, `CacheMemoryContext`).                                            |
| `ident`         | `text`   | Context identification string, truncated at 1024 bytes.                                                                 |
| `type`          | `text`   | Allocator/context type name.                                                                                            |
| `level`         | `int4`   | 1-based depth in the memory context tree; matches the context's index in `path`.                                        |
| `path`          | `int4[]` | Array of transient numeric IDs from `TopMemoryContext` (element 1) through intermediate parents to the current context. |
| `total_bytes`   | `int8`   | Total bytes allocated for this context.                                                                                 |
| `total_nblocks` | `int8`   | Total number of memory blocks allocated for this context.                                                               |
| `free_bytes`    | `int8`   | Free space in bytes within allocated blocks.                                                                            |
| `free_chunks`   | `int8`   | Total number of free chunks.                                                                                            |
| `used_bytes`    | `int8`   | Used space in bytes.                                                                                                    |

## 3. Access Control and Transient ID Consistency

- **Privileges**: By default, `pg_backend_memory_contexts` can be queried only by superusers or roles granted `pg_read_all_stats`.
- **Transient Path IDs**: Because the numeric IDs in `path` are generated transiently per view evaluation, self-joining the view directly across two separate evaluations can mismatch IDs. The PostgreSQL documentation recommends materializing a single scan in a Common Table Expression (CTE) when summing a subtree (for example, summing `total_bytes` across `CacheMemoryContext` and all descendants by matching `c1.path[c2.level] = c2.path[c2.level]`).

## 4. Relevance to `developing-today/code`

Hierarchical arena/context accounting with a snapshot-consistent tree path and explicit separation of `total_bytes`, `used_bytes`, and `free_bytes` provides a clean reference pattern for structured runtime diagnostics and memory-introspection views.

## 5. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that cited PostgreSQL documentation URLs resolve.

| Column          | Type     | Semantics                                                                                                               |
| --------------- | -------- | ----------------------------------------------------------------------------------------------------------------------- |
| `name`          | `text`   | Name of the memory context (e.g., `TopMemoryContext`, `CacheMemoryContext`).                                            |
| `ident`         | `text`   | Context identification string, truncated at 1024 bytes.                                                                 |
| `type`          | `text`   | Allocator/context type name.                                                                                            |
| `level`         | `int4`   | 1-based depth in the memory context tree; matches the context's index in `path`.                                        |
| `path`          | `int4[]` | Array of transient numeric IDs from `TopMemoryContext` (element 1) through intermediate parents to the current context. |
| `total_bytes`   | `int8`   | Total bytes allocated for this context.                                                                                 |
| `total_nblocks` | `int8`   | Total number of memory blocks allocated for this context.                                                               |
| `free_bytes`    | `int8`   | Free space in bytes within allocated blocks.                                                                            |
| `free_chunks`   | `int8`   | Total number of free chunks.                                                                                            |
| `used_bytes`    | `int8`   | Used space in bytes.                                                                                                    |
