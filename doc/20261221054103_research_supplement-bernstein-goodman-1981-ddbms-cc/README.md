# Research Supplement: Bernstein & Goodman (1981) -- Concurrency Control in Distributed Database Systems

- **Batch**: `21513-b477` (`offset-producer-seat`, Track A: `A634-A636`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - P. A. Bernstein and N. Goodman, "Concurrency Control in Distributed Database Systems," _ACM Computing Surveys_, Vol. 13, No. 2, pp. 185-221, June 1981: https://doi.org/10.1145/356842.356846

## Overview

Bernstein and Goodman (1981) consolidated the field of distributed database concurrency control by decomposing serializability enforcement into two orthogonal subproblems -- read-write (`rw`) synchronization and write-write (`ww`) synchronization -- and demonstrating how modular solutions to each subproblem combine into 48 principal concurrency control methods.

## Core Decomposition and Taxonomy

1. **Distributed Coordination Challenge**: In a distributed DBMS, transactions touch data stored across multiple computers, and no single site can instantaneously observe global state without communication latency.
2. **Read-Write (`rw`) vs. Write-Write (`ww`) Synchronization**:
   - `rw` synchronization orders conflicting read and write operations on the same data item across transactions.
   - `ww` synchronization orders conflicting write operations on the same data item (for example, via Thomas Write Rule or exclusive write locks).
   - A combined algorithm is serializable if the `rw` and `ww` serialization orders are mutually consistent (acyclic combined serialization graph).
3. **Two Fundamental Mechanism Families**:
   - **Two-Phase Locking (2PL)** variants (basic, primary-copy, voting, centralized) enforce ordering dynamically via lock acquisition/release phases.
   - **Timestamp Ordering (T/O)** variants (basic, Thomas Write Rule, multiversion, conservative) enforce a static predetermined timestamp order without deadlocks.

## Relevance to `developing-today/code`

- **Hybrid Protocol Reasoning**: Separating `rw` from `ww` conflict handling clarifies why systems can safely pair snapshot/multiversion reads with optimistic or lock-based write serialization, provided the two orders remain consistent.
- **Failure and Latency Trade-offs**: Contrasting centralized vs. distributed 2PL and T/O informs how replicated metadata services balance round-trip coordination cost against abort rates.
