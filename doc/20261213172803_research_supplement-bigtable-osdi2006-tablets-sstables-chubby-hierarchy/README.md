# Research Supplement: Bigtable (OSDI 2006) -- Tablets, SSTables & 3-Level Chubby Hierarchy

- **Batch**: `21513-b119` (`code-producer-seat`)
- **Track / Cells**: Track A (`A157`-`A159`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the sparse multidimensional sorted-map data model, immutable SSTable storage architecture, Chubby-backed master/tablet-server liveness protocol, and bounded 3-level tablet location hierarchy from [Bigtable: A Distributed Storage System for Structured Data (Chang et al., OSDI 2006)](https://www.usenix.org/legacy/event/osdi06/tech/chang/chang.pdf).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Sparse Multidimensional Sorted Map & Tablets

- **Data Model**: Bigtable exposes a sparse, distributed, persistent multidimensional sorted map indexed by `(row:string, column:string, timestamp:int64) -> string`.
- **Single-Row Atomicity & Lexicographic Partitioning**: Reads and writes to a single row key are atomic (regardless of how many columns are touched), while cross-row transactions are intentionally omitted. Rows are ordered lexicographically and dynamically partitioned into contiguous row-range **tablets** (typically 100--200 MB), which serve as the unit of distribution and load balancing.
- **Persistence on GFS via SSTables**: Mutations are appended to a commit log on GFS and inserted into an in-memory sorted buffer (**memtable**); minor/merging/major compactions flush and merge memtables into immutable, ordered **SSTable** files on GFS (each containing data blocks plus a block index), keeping tablet servers stateless across restarts.

### 2.2 Bounded 3-Level Tablet Location Hierarchy & Chubby Liveness

- **3-Level B+-Tree-Like Location Hierarchy**:
  1. A **Chubby** file stores the location of the **root tablet**.
  2. The **root tablet** (the first tablet of the special `METADATA` table, which is **never split** to guarantee the hierarchy never exceeds 3 levels) stores the locations of all other `METADATA` tablets.
  3. Each **`METADATA` tablet** stores the locations of a set of user tablets keyed by `(table id, end row)`. Clients cache tablet locations and contact tablet servers directly without routing data reads/writes through the Bigtable master.
- **Chubby Coordination & Exclusive Locks**: Each tablet server acquires an exclusive lock on a uniquely named file in a Chubby directory at startup. If a tablet server loses its Chubby lock, it stops serving tablets; the master detects liveness via Chubby, deletes the server's lock file to fence it out permanently before reassigning its tablets, and kills itself if its own Chubby session expires.

## 3. Architecture & Operational Guardrails

| Hazard                                             | Root Cause                                                                                                  | Guardrail                                                                                                                        |
| -------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------- |
| Write hotspotting on a single tablet server        | Choosing monotonically increasing row keys (e.g., raw timestamps) that funnel all writes to the tail tablet | Design row keys for locality and even spread (e.g., reverse domain names or hashed/salted prefixes)                              |
| Split-brain tablet serving after network partition | Allowing a tablet server to continue serving after its Chubby lease expires                                 | Enforce strict Chubby session-expiry self-fencing and master lock-file deletion before tablet reassignment                       |
| Master becoming a data-path bottleneck             | Routing client reads/writes through the cluster master                                                      | Keep the master strictly on the control plane (assignment/load-balancing) and let clients cache the 3-level `METADATA` hierarchy |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Bigtable: A Distributed Storage System for Structured Data (Chang et al., OSDI 2006) -- USENIX](https://www.usenix.org/legacy/event/osdi06/tech/chang/chang.pdf)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Write hotspotting on a single tablet server | Choosing monotonically increasing row keys (e.g., raw timestamps) that funnel all writes to the tail tablet | Design row keys for locality and even spread (e.g., reverse domain names or hashed/salted prefixes) |
  | Split-brain tablet serving after network partition | Allowing a tablet server to continue serving after its Chubby lease expires | Enforce strict Chubby session-expiry self-fencing and master lock-file deletion before tablet reassignment |
  | Master becoming a data-path bottleneck | Routing client reads/writes through the cluster master | Keep the master strictly on the control plane (assignment/load-balancing) and let clients cache the 3-level `METADATA` hierarchy |
