# Research Supplement: PostgreSQL `pg_shmem_allocations_numa` View

- **Track / Cells**: Track H (`H541-H543`)
- **Batch**: `21513-b409` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [PostgreSQL Documentation: `pg_shmem_allocations_numa`](https://www.postgresql.org/docs/current/view-pg-shmem-allocations-numa.html)
  - [PostgreSQL Documentation: `pg_shmem_allocations`](https://www.postgresql.org/docs/current/view-pg-shmem-allocations.html)

## Overview

The `pg_shmem_allocations_numa` system view reports how allocations in PostgreSQL's main shared memory segment are distributed across NUMA memory nodes. It covers both core PostgreSQL shared memory structures and shared memory allocated by extensions through the standard shared memory request APIs.

## View Schema

| Column      | Type   | Description                                               |
| ----------- | ------ | --------------------------------------------------------- |
| `name`      | `text` | Name of the shared memory allocation                      |
| `numa_node` | `int4` | Identifier of the NUMA node                               |
| `size`      | `int8` | Size of the allocation on that NUMA memory node, in bytes |

## Scope, Limitations, and Operational Warning

- **Exclusions**: The view does not report anonymous shared memory allocations (allocated directly via `ShmemAlloc()`) and does not include memory allocated through the dynamic shared memory (DSM) infrastructure.
- **Page-Faulting Side Effect**: Determining the NUMA node for each page requires touching all memory pages of the main shared memory segment. Querying this view forces physical allocation of any untouched shared memory pages, which may cause them to be allocated on a single NUMA node depending on OS NUMA policy and configuration.
- **Access Control**: By default, `pg_shmem_allocations_numa` is readable only by superusers or roles granted membership in `pg_read_all_stats`.

## Specification and Design Takeaways

1. **Observability Side-Effect Awareness**: Diagnostic views that inspect OS page placement can mutate lazy-allocation state; monitoring tools should avoid blindly polling `pg_shmem_allocations_numa` immediately after startup before NUMA interleaving or warm-up policies take effect.
2. **Companion View Pairing**: Combine `pg_shmem_allocations` (offsets, padding, unused/anonymous totals) with `pg_shmem_allocations_numa` (per-node residency) when auditing memory locality on multi-socket hosts.
