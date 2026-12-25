# Research Supplement: Google Megastore (CIDR 2011) -- Entity Groups, Synchronous Paxos & Coordinator Reads

- **Batch**: `21513-b140` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A184`-`A186`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Google's Megastore architecture -- specifically entity-group partitioning, synchronous multi-datacenter Paxos replication layered over Bigtable, local vs. global index semantics, and datacenter Coordinator servers for fast local reads -- from Baker et al., [Megastore: Providing Scalable, Highly Available Storage for Interactive Services (CIDR 2011)](https://www.cidrdb.org/cidr2011/Papers/CIDR11_Paper32.pdf).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Entity Groups & Strongly Typed Schema Over Bigtable

- **Two-Pronged Scale & Availability Split**: Megastore partitions application data into a vast space of small, independent **entity groups**, each synchronously replicated across geographically separated datacenters via its own Paxos log while relying on Bigtable for single-datacenter storage and sharding.
- **ACID Boundary**: Full serializable ACID transactions and **local indexes** execute strictly within a single entity group (where entities share a contiguous row-key prefix in Bigtable). Cross-entity-group operations avoid synchronous global locks and instead rely on higher-cost mechanisms (two-phase commit or asynchronous messaging queues), while **global indexes** span entity groups without single-group ACID atomicity.
- **Strongly Typed Properties**: Schemas declare tables, entities, and named typed properties (strings, numeric types, or Protocol Buffers), emphasizing cost-transparent APIs rather than arbitrary query-time relational joins.

### 2.2 Synchronous Paxos, Fast Writes & Coordinator Fast Reads

- **No Permanent Master**: Megastore selects leaders per individual log position rather than maintaining a single permanent master replica. A majority quorum of replicas must acknowledge each Paxos log append before commit; in the common case, a fast-write path completes in a single inter-datacenter round trip.
- **Optimistic Concurrency & Contention**: Concurrent writes to the same entity group race for the next log position; losing writers observe the victorious write, abort, and retry. Advisory locking or front-end session affinity batching is used to reduce contention on hot entity groups.
- **Coordinator Servers for Fast Local Reads**: To satisfy current reads locally at any replica without inter-replica RPCs, each datacenter runs a **Coordinator** service tracking the set of entity groups for which its local replica has observed all committed Paxos writes. If an entity group is present in the local Coordinator's tracked set, the replica serves current reads directly; if uncertain or invalidated, the read falls back to a majority/consensus check.

## 3. Architecture & Operational Guardrails

| Hazard                                               | Root Cause                                                                                                  | Guardrail                                                                                                                           |
| ---------------------------------------------------- | ----------------------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- |
| Write-throughput bottleneck on a single entity group | Grouping too many unrelated records into one entity group (all writes serialize through one Paxos log)      | Partition entity groups along natural ownership boundaries (e.g., per user profile or per blog) so hot writes stay independent      |
| High-latency or aborted multi-entity workflows       | Designing frequent transactions that span multiple entity groups instead of co-locating transactional state | Co-locate strictly atomic state inside one entity group and use asynchronous queues for cross-group side effects                    |
| Stale local reads after replica lag or partition     | Serving local reads without verifying Coordinator tracking membership                                       | Enforce Coordinator validation on current reads and fall back to Paxos catch-up whenever a replica drops out of the Coordinator set |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Megastore: Providing Scalable, Highly Available Storage for Interactive Services -- CIDR 2011 (PDF)](https://www.cidrdb.org/cidr2011/Papers/CIDR11_Paper32.pdf)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Write-throughput bottleneck on a single entity group | Grouping too many unrelated records into one entity group (all writes serialize through one Paxos log) | Partition entity groups along natural ownership boundaries (e.g., per user profile or per blog) so hot writes stay independent |
  | High-latency or aborted multi-entity workflows | Designing frequent transactions that span multiple entity groups instead of co-locating transactional state | Co-locate strictly atomic state inside one entity group and use asynchronous queues for cross-group side effects |
  | Stale local reads after replica lag or partition | Serving local reads without verifying Coordinator tracking membership | Enforce Coordinator validation on current reads and fall back to Paxos catch-up whenever a replica drops out of the Coordinator set |
