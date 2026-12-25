# Akkio (OSDI '18): Managing Geo-Distributed Datastore Locality at Scale with Micro-Shards

- **Batch**: `21513-b313` (`Track A`, cells `A415`-`A417`)
- **Primary Source**: https://www.usenix.org/system/files/osdi18-annamalai.pdf
- **Presentation**: https://www.usenix.org/conference/osdi18/presentation/annamalai
- **Citation**: Muthukaruppan Annamalai, Kaushik Ravichandran, Harish Srinivas, Igor Zinkovsky, Luning Pan, Tony Savor, David Nagle, and Michael Stumm, _Sharding the Shards: Managing Datastore Locality at Scale with Akkio_, 13th USENIX Symposium on Operating Systems Design and Implementation (OSDI '18).
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Motivation and the Micro-Shard (u-Shard) Abstraction

Replicating every dataset across all global datacenters incurs prohibitive storage and WAN bandwidth overhead when 3 replicas already suffice for durability and latency. Yet static placement degrades whenever access locality shifts -- either from user travel or, more frequently, from diurnal load-balancing shifts that move up to 50% of peak service traffic to remote datacenters.

Akkio is a locality management service layered between client applications and underlying geo-distributed datastores (deployed at Facebook since 2014, managing ~100 PB across trillions of u-shards and tens of millions of accesses/sec across ZippyDB, Cassandra, and three internal stores).

- **Shards vs. u-Shards**: Datastore shards are gigabyte-scale administrative units sized for load balancing and recovery. **Micro-shards (u-shards)** are application-defined fine-grained working sets (~1 KB to ~1 MB, such as a single user's feed or profile data) that exhibit strong access locality and can be migrated orders of magnitude more cheaply than full shards.

## 2. Architecture and Data Placement Service (DPS)

Akkio decouples locality tracking from storage internals:

1. **Metadata Database & Access Tracking**: Tracks current u-shard placement and batched time-windowed access-count histograms per datacenter. Locality datasets can be shared across multiple services keyed on the same entity (e.g., user ID).
2. **Sub-Optimal Placement Hints**: Akkio clients detect when a u-shard is being accessed remotely and send asynchronous placement hints to the **Data Placement Service (DPS)**. New u-shards are also provisioned through the DPS using the requesting region and backend capacity.
3. **Scoring Policy and Migration Eligibility**:
   - Eliminate candidate placements that include hot/overloaded datacenters.
   - Compute per-datacenter scores from access counts over the last `N` days, sum them per candidate replica-set placement, and select the highest-scoring placement (breaking ties via resource utilization).
   - Acquire a per-u-shard migration lock (aborting cleanly if another DPS instance is already acting on it) and trigger migration if the optimal placement differs from the current one.

## 3. Consistency Preservation During Migration

Akkio maps each u-shard onto an underlying datastore replica set matching its required replication and consistency semantics, and enforces that consistency level while migrating a u-shard between replica sets:

- Strongly consistent reads continue routing to the primary replica; eventually consistent reads may be served by secondaries.
- Production deployments demonstrated ~40% smaller storage footprint, ~50% lower WAN traffic, and ~50% lower perceived access latency compared to broad static replication.

## 4. Operational Invariants for Spec-Gen Tooling

- Keep migration units application-aligned (KB--MB scale) rather than coupling placement decisions to GB-scale storage shards.
- Always gate automated geo-migrations on datacenter capacity/hotness filters and per-unit locks so diurnal traffic spikes do not induce migration thrashing.
- **Citation**: Muthukaruppan Annamalai, Kaushik Ravichandran, Harish Srinivas, Igor Zinkovsky, Luning Pan, Tony Savor, David Nagle, and Michael Stumm, *Sharding the Shards: Managing Datastore Locality at Scale with Akkio*, 13th USENIX Symposium on Operating Systems Design and Implementation (OSDI '18).
