# Research Supplement: Bernstein, Shipman, and Rothnie (1980) - Concurrency Control in SDD-1

- **Batch / Track**: `21513-b518` / Track A (`A688-A690`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: P. A. Bernstein, D. W. Shipman, and J. B. Rothnie Jr., "Concurrency Control in a System for Distributed Databases (SDD-1)", _ACM Transactions on Database Systems (TODS)_, Vol. 5, No. 1, March 1980, pp. 18-51, https://doi.org/10.1145/320128.320130

## 1. Core Architectural Idea

SDD-1 was one of the first general-purpose distributed relational database systems. Instead of enforcing global two-phase locking (2PL) across all transactions at runtime, SDD-1 pre-analyzes predefined **transaction classes** (characterized by their read-sets and write-sets) using a **conflict graph** to select the weakest -- and cheapest -- synchronization protocol sufficient to preserve serializability.

## 2. Conflict Graph Analysis and Protocols (`P1`-`P4`)

- **Transaction Classes**: Database administrators define classes by read-set, write-set, and originating site. A static conflict graph connects classes with read-write (r-w) and write-write (w-w) edges.
- **Timestamp Ordering and Thomas Write Rule**: Every transaction receives a globally unique timestamp `(local_clock, site_id)` kept loosely synchronized via Lamport-style clock updates. Storage sites apply writes under the **Thomas Write Rule**, ignoring obsolete writes whose timestamp is older than the stored item's write timestamp.
- **Protocol Hierarchy**:
  - `P1`: Used when a transaction class participates in no conflict-graph cycles; executes locally with no inter-site synchronization beyond timestamped write propagation.
  - `P2` / `P3`: Used when a class participates in r-w or w-w cycles; requires waiting until all conflicting classes have advanced their timestamps past the transaction's timestamp (preventing non-serializable read/write interleavings).
  - `P4`: Conservative fallback protocol for unanticipated ad-hoc transactions not pre-analyzed in the conflict graph, requiring full synchronization against all classes.

## 3. Historical Significance and Trade-Offs

- **Strengths**: Avoids distributed deadlocks entirely (timestamp ordering is deadlock-free) and minimizes coordination latency for well-known, non-conflicting transaction classes.
- **Limitations**: Static class definitions and conservative timestamp waits can degrade performance when workloads are highly dynamic or when a slow site delays timestamp advancement across conflicting classes. Later systems retained timestamp ordering and conflict-graph analysis in deterministic databases (e.g., Calvin) and multi-version timestamp ordering (MVTO).
