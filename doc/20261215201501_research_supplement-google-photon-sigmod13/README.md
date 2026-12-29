# Research Supplement: Google Photon (SIGMOD 2013)

- **Batch**: `21513-b221` (`code-producer-seat`)
- **Track / Tasks**: Track A (`A292`, `A293`, `A294`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - R. Ananthanarayanan et al., _Photon: Fault-tolerant and Scalable Joining of Continuous Data Streams_, ACM SIGMOD 2013: https://static.googleusercontent.com/media/research.google.com/en//pubs/archive/41318.pdf

## 1. Active-Active Multi-Datacenter Stream Joining (A292)

Photon is Google's real-time distributed stream-joining system (joining continuous foreign-event streams such as ad clicks with primary-event streams such as search queries) designed for billing and revenue-critical pipelines requiring **exactly-once** semantics and automatic survival of whole-datacenter outages.

Unlike an RDBMS foreign-key join, Photon must tolerate out-of-order and delayed arrivals (joining a click whenever its matching query becomes available). To achieve datacenter-level fault tolerance without manual failover, Photon runs identical, independent pipelines **in parallel across multiple geographically distributed datacenters** (each reading every event):

- **At-least-once delivery**: Each datacenter's **Dispatcher** continuously tails thousands of growing GFS/Colossus log files, persists progress, and retries unjoined events with exponential backoff until the event is joined.
- **At-most-once deduplication**: All parallel pipelines coordinate through a single globally consistent, synchronously replicated **IdRegistry** so each click ID is registered and emitted at most once across all datacenters.

## 2. Pipeline Architecture: Dispatcher, EventStore, and Joiner (A293)

Within each datacenter, three core stateless or locally stateful workers execute the join loop:

1. **Dispatcher**: Reads foreign events (clicks) from continuously appended log files and dispatches them to Joiners.
2. **EventStore**: Serves lookups for the primary stream (queries) keyed by event ID.
3. **Joiner**:
   - Looks up the corresponding query in EventStore; if absent, returns a failure to the Dispatcher for retry.
   - If found, attempts a conditional insert of the click ID into the global **IdRegistry**.
   - If the click ID already exists in IdRegistry, the Joiner treats it as already joined by another pipeline/retry and drops the duplicate.
   - Otherwise, writes the joined event to output logs (with offline recovery procedures covering the narrow crash window between IdRegistry registration and output log write).

Event IDs embed timestamps synchronized against TrueTime servers (GPS + atomic clocks) so bounded clock uncertainty allows time-windowed state retention and deterministic shard mapping.

## 3. Scaling the PaxosDB-Backed `IdRegistry` (A294)

The **IdRegistry** is an in-memory key-value store backed by **PaxosDB** (synchronous Paxos replication across a majority of multi-datacenter replicas, such as 5 replicas spanning East, Mid-West, and West Coast, with automatic master election and multi-row conditional transactions). Photon scales PaxosDB to millions of joins per minute using three techniques:

| Scaling Mechanism        | How It Works                                                                                                                                                                                                                                        |
| :----------------------- | :-------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Time-Range Sharding**  | Partitions independent event IDs across parallel PaxosDB shards using immutable time-interval shard configs (for example, `[start_time, end_time) -> num_shards`) so shard count can grow without breaking deterministic lookup for historical IDs. |
| **Client-Side Batching** | Joiner clients bundle multiple independent registration requests into a single RPC to amortize network overhead.                                                                                                                                    |
| **Server-Side Batching** | RPC threads enqueue incoming requests in memory while a single Paxos thread drains batches into one multi-row Paxos transaction per consensus round.                                                                                                |

## 4. Implementation Checklist for Spec-Gen Tooling

- Separate at-least-once ingestion/retry loops from a narrow, strongly consistent deduplication store when designing active-active multi-region stream pipelines.
- Version shard configurations by immutable event-time intervals so resharding never invalidates in-flight deduplication lookups.
- Combine client-side RPC batching with server-side consensus batching to amortize WAN Paxos/Raft commit latency.
