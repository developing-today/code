# Research Supplement: PostgreSQL pg_shmem_allocations System View

- **Batch**: `21513-b391` (Track H, cells `H517-H519`)
- **Primary Sources**:
  - PostgreSQL Documentation, _pg_shmem_allocations_: <https://www.postgresql.org/docs/current/view-pg-shmem-allocations.html>
  - PostgreSQL Documentation, _pg_shmem_allocations_numa_: <https://www.postgresql.org/docs/current/view-pg-shmem-allocations-numa.html>

## 1. Scope and Visibility

Introduced in PostgreSQL 13, `pg_catalog.pg_shmem_allocations` inspects allocations made inside the server's main shared memory segment, covering both core PostgreSQL subsystems and shared-preload extensions requesting shared memory via `ShmemRequestStruct()` or `ShmemRequestHash()`. It does **not** report allocations created through the dynamic shared memory (DSM) infrastructure.

By default, reading `pg_shmem_allocations` requires superuser privileges or membership in the `pg_read_all_stats` predefined role (added in PostgreSQL 15).

## 2. Schema and Interpretation

| Column           | Type   | Semantics                                                                                           |
| ---------------- | ------ | --------------------------------------------------------------------------------------------------- |
| `name`           | `text` | Allocation name; `NULL` for unused free space, `<anonymous>` for direct `ShmemAlloc()` allocations. |
| `off`            | `int8` | Starting byte offset in the main shared memory segment (`NULL` for `<anonymous>` allocations).      |
| `size`           | `int8` | Requested allocation size in bytes.                                                                 |
| `allocated_size` | `int8` | Actual size in bytes including alignment padding (equals `size` for `<anonymous>` and free space).  |

## 3. Companion NUMA View Caveat

PostgreSQL also provides `pg_shmem_allocations_numa` to inspect per-NUMA-node distribution of main shared memory allocations. Querying `pg_shmem_allocations_numa` touches every page of the shared memory segment to determine its NUMA node, which forces physical page allocation if pages were not yet faulted in (potentially concentrating memory on a single NUMA node depending on OS policy).

## 4. Verification Notes

This supplement is documentation-only (`compiled_by_producer: false`). Landing verification should confirm clean `git am --3way` application, ASCII hygiene, and that the PostgreSQL documentation URLs resolve.

- PostgreSQL Documentation, _pg_shmem_allocations_: <https://www.postgresql.org/docs/current/view-pg-shmem-allocations.html>
- PostgreSQL Documentation, _pg_shmem_allocations_numa_: <https://www.postgresql.org/docs/current/view-pg-shmem-allocations-numa.html>
  | Column | Type | Semantics |
  | --- | --- | --- |
  | `name` | `text` | Allocation name; `NULL` for unused free space, `<anonymous>` for direct `ShmemAlloc()` allocations. |
  | `off` | `int8` | Starting byte offset in the main shared memory segment (`NULL` for `<anonymous>` allocations). |
  | `size` | `int8` | Requested allocation size in bytes. |
  | `allocated_size` | `int8` | Actual size in bytes including alignment padding (equals `size` for `<anonymous>` and free space). |
