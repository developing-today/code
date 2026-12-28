# Research Supplement: The Google File System (SOSP 2003) -- 64 MB Chunks, Leases & Atomic Record Append

- **Batch**: `21513-b122` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A160`-`A162`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes the large-chunk architecture, single-master control/data-plane separation, lease-based mutation ordering, and at-least-once atomic record append semantics from [The Google File System (Ghemawat, Gobioff & Leung, SOSP 2003)](https://research.google.com/archive/gfs-sosp2003.pdf).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Single Master, 64 MB Chunks & Control/Data-Plane Separation

- **Workload-Driven Design**: Designed for multi-GB files, streaming reads, and append-heavy workloads on commodity hardware where component failures are the norm rather than the exception.
- **64 MB Fixed Chunks**: Files are divided into 64 MB chunks (each replicated across 3 commodity Linux chunkservers by default). Large chunks keep metadata compact enough to fit entirely in the single master's RAM and reduce client-master RPC frequency.
- **Data-Plane Bypass**: Clients query the master only for chunk handles and replica locations (caching metadata locally), then stream bulk reads and writes directly with chunkservers -- the master never touches file payload bytes.

### 2.2 Primary Leases & Atomic Record Append

- **Lease-Based Mutation Ordering**: To minimize master load during writes, the master grants a time-bounded **chunk lease** to one replica (the **primary**). The primary picks a serial order for all concurrent mutations to that chunk, and all secondary replicas apply mutations in the exact same serial order.
- **At-Least-Once Atomic Record Append**: Unlike POSIX offset writes, GFS's `record append` allows many clients to append concurrently to the same file without distributed locking. The primary chooses the append offset and returns it to the client; if a secondary fails, the client retries, meaning a record is guaranteed to be written atomically **at least once** at a GFS-chosen offset, while replicas may contain **padding or duplicate records** that readers must skip or deduplicate (for example via record checksums and unique IDs).

## 3. Architecture & Operational Guardrails

| Hazard                                                    | Root Cause                                                                             | Guardrail                                                                                                          |
| --------------------------------------------------------- | -------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------ |
| Duplicate or padded records breaking downstream consumers | Assuming distributed append logs are strictly exactly-once without client-side framing | Frame records with checksums and unique sequence/record IDs so readers can discard padding and deduplicate retries |
| Master RAM exhaustion under small-file workloads          | Storing millions of tiny files in a single-master in-memory metadata namespace         | Pack small objects into larger container files/archives or shard metadata across multiple master cells             |
| Master becoming a bandwidth bottleneck                    | Routing file data through the metadata server                                          | Keep metadata lookup strictly decoupled from direct client-to-storage data transfers                               |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [The Google File System (Ghemawat, Gobioff & Leung, SOSP 2003) -- Google Research](https://research.google.com/archive/gfs-sosp2003.pdf)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Master RAM exhaustion under small-file workloads | Storing millions of tiny files in a single-master in-memory metadata namespace | Pack small objects into larger container files/archives or shard metadata across multiple master cells |
  | Master becoming a bandwidth bottleneck | Routing file data through the metadata server | Keep metadata lookup strictly decoupled from direct client-to-storage data transfers |
