# Research Supplement: Michael Stonebraker (1981) -- Operating System Support for Database Management

- **Batch / Cell**: `21513-b421` / Track A (`A559-A561`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [M. Stonebraker, "Operating System Support for Database Management", Communications of the ACM, Vol. 24, No. 7, pp. 412-418, July 1981 (DOI: 10.1145/358699.358703)](https://www.semanticscholar.org/paper/Operating-system-support-for-database-management-Stonebraker/ce7365be3b8bf8d25a93b31654b6489f2de3a7f8)
  - [DBLP Record: CACM Vol. 24 (1981)](https://dblp.org/db/journals/cacm/cacm24)
  - [Readings in Database Systems (3rd Ed., Stonebraker & Hellerstein)](https://educate.elsevier.com/book/details/9780080572895)

## 1. Core Thesis

Drawing on implementation experience with INGRES on UNIX, Stonebraker (1981) examines why general-purpose operating system abstractions frequently mismatch the performance and correctness needs of a relational Database Management System (DBMS), and why production DBMS engines routinely bypass or override OS defaults.

## 2. Key OS vs. DBMS Tension Areas

- **Buffer Pool Management vs. OS Page Cache**: General-purpose OS LRU replacement performs poorly on database access patterns (such as sequential scans and nested-loop index probes where MRU or domain-aware replacement is superior), and OS caches lack the write-ordering control required for Write-Ahead Logging (WAL) durability invariants.
- **File System Layout and Prefetching**: Standard file systems optimize for small/medium general files rather than large contiguous extents and query-plan-driven prefetching across logical page chains.
- **Process Structure and Scheduling**: Multi-user DBMS architectures trade off process-per-user vs. server-pool designs; OS preemptive scheduling can create convoy effects when a thread holding a hot internal latch or lock is descheduled.
- **Crash Recovery and Durability**: Ensuring atomic log-before-data flush ordering requires explicit control over when dirty pages reach stable storage, which standard buffered OS I/O obscures.

## 3. Relevance to `developing-today/code`

Stonebraker's 1981 analysis remains the canonical checklist when designing storage engines, custom buffer pools, or WAL-backed persistence layers in `developing-today/code` -- clarifying when to delegate to OS primitives vs. managing caching, flushing, and concurrency explicitly.

## 4. Verification Checklist for Integrator

- Verify all source URLs resolve and match Stonebraker (1981), CACM 24(7):412-418.
- Confirm ASCII cleanliness and markdown formatting (`git diff --check`).
