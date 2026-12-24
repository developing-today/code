# Research Supplement: Daley & Dennis (1968) -- Virtual Memory, Processes, and Sharing in MULTICS

- **Batch**: `21513-b563` (Track A, items `A748-A750`)
- **Primary References**:
  - [DBLP Record: R. C. Daley & J. B. Dennis, CACM 11(5):306-312, May 1968](https://dblp.org/db/journals/cacm/cacm11)
  - [MIT Saltzer Bibliography Reference](https://web.mit.edu/saltzer/www/publications/nbo/nbo.html)
  - [Multics Virtual Memory Architecture Notes](https://selavo.lv/kursi/osi-m/notes/l13_multics.pdf)
- **Tracking**: Refs #21513, Refs #18437, Refs #20785

## 1. Two-Dimensional Segmented Virtual Memory

Published in _Communications of the ACM_ Vol. 11, No. 5 (May 1968, pp. 306--312; DOI `10.1145/363095.363139`), Robert C. Daley and Jack B. Dennis detailed how Multics combined segmentation and paging to support process isolation, dynamic linking, and safe inter-process sharing of both procedures and data. Rather than exposing a single flat linear address space, Multics addressed memory via a two-part generalized address `(segment_number, word_offset)`.

## 2. Per-Process Descriptor Segments and Per-Segment Page Tables

A key architectural choice described by Daley and Dennis is the separation between per-process naming and per-segment physical storage:

1. **Per-Process Descriptor Segment (DS)**: Each process owns its own Descriptor Segment (located by a Descriptor Base Register, DBR, swapped on context switch). Because segment numbers are local to a process's DS, two processes sharing the same code or data segment can assign it completely different segment numbers without conflict.
2. **Per-Segment Page Tables**: Page tables belong to segments rather than to individual processes. All processes referencing a shared segment point their Descriptor Segment entries to the same segment page table and underlying physical frames, keeping the paging environment invariant across context switches and eliminating duplicate page-table bookkeeping for shared code and data.
3. **Dynamic Linking and Pure Procedures**: Because procedures can be shared across processes under different segment numbers, Multics pioneered linkage sections and trap-on-first-use dynamic linking so pure (read-only) executable code could invoke external segments without mutating shared text pages.

## 3. Protection and Sharing Semantics

Access permissions (read, write, execute) live in each process's segment descriptor rather than on individual pages. That allows one process to map a segment read-only while another holds read-write access, cleanly decoupling sharing mechanics from per-process privilege boundaries.

## 4. Relevance to developing-today/code

For shared-memory IPC, capability-scoped memory regions, and dynamic module loading in `developing-today/code`:

1. Separating local handles/indices from shared underlying backing tables allows independent components to share immutable data cleanly without global address collisions.
2. Enforcing access rights at the descriptor/handle boundary (rather than mutating shared backing pages) preserves least-privilege isolation across tenants or services.
