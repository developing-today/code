# Research Supplement: PostgreSQL `pg_dsm_registry_allocations` View (H538-H540)

- **Batch**: `21513-b407` (`offset-producer-seat`)
- **Track**: Track H (`H538-H540`)
- **Issues**: Refs #21513, Refs #18437, Refs #20785
- **Base SHA**: `ca5c4c043eddb3e0bc8ce1591fc29586c9536c2a`
- **Primary Sources**:
  - PostgreSQL 19 Documentation, Section 53.8 `pg_dsm_registry_allocations`: https://www.postgresql.org/docs/current/view-pg-dsm-registry-allocations.html
  - PostgreSQL 19 Release Notes (Section E.1): https://www.postgresql.org/docs/current/release-19.html

## 1. Specification Summary

Introduced in **PostgreSQL 19**, the read-only system view **`pg_dsm_registry_allocations`** exposes shared memory allocations tracked in PostgreSQL's **Dynamic Shared Memory (DSM) registry**, including named shared memory allocations created by extensions without requiring `shared_preload_libraries`.

## 2. Schema Columns and Access Control

Columns documented in Table 53.8 of PostgreSQL 19:

- `name` (`text`): the registered name of the allocation in the DSM registry.
- `type` (`text`): the kind of allocation -- one of **`segment`** (dynamic shared memory segment), **`area`** (dynamic shared memory area / DSA), or **`hash`** (dynamic shared memory hash table / dshash).
- `size` (`int8`): size of the allocation in bytes, or **`NULL`** for registry entries that failed initialization.

**Access Control**: By default, `pg_dsm_registry_allocations` can be read only by **superusers** or roles granted the privileges of **`pg_read_all_stats`**.

## 3. Relevance to `developing-today/code`

- **Extension Shared-Memory Observability**: `pg_dsm_registry_allocations` closes an observability gap between fixed startup shared memory (`pg_shmem_allocations`) and dynamically registered extension state (`segment`, `area`, `hash`), making failed-initialization entries (`size IS NULL`) and per-extension memory footprint directly queryable.
- **Registry Diagnostics Pattern**: Representing dynamic shared-memory resources with a typed catalog (`segment` / `area` / `hash`) and explicit `NULL` sizing for failed initializations provides a clean introspection template for multi-process Rust/native shared-memory registries.
