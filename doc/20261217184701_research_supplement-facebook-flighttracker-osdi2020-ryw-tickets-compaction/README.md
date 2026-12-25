# FlightTracker (OSDI '20): Read-Your-Writes Consistency via Tickets Across Read-Optimized Stores

- **Batch**: `21513-b311` (`Track A`, cells `A412`-`A414`)
- **Primary Source**: https://www.usenix.org/system/files/osdi20-shi.pdf
- **Citation**: Xiao Shi, Scott Pruett, Kevin Doherty, Jinyu Han, Dmitri Petrov, Jim Carrig, John Hugg, and Nathan Bronson, _FlightTracker: Consistency across Read-Optimized Online Stores at Facebook_, 14th USENIX Symposium on Operating Systems Design and Implementation (OSDI '20), pp. 407--423.
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. Problem Context and Consistency Choice

Large-scale social media platforms exhibit extreme read amplification across an asynchronously coupled federation of caches, database replicas, and custom indexes (such as TAO). Stronger global models like linearizability or full causal consistency would stall local reads whenever a regional replica lags by several seconds behind a desired read timestamp. Conversely, bounded staleness fails to guarantee that users immediately observe their own mutations.

FlightTracker targets **Read-Your-Writes (RYW)** consistency across heterogeneous stores for billions of users and over 10^15 queries per day while preserving the low latency, high availability, and local-read efficiency of asynchronous replication. Under RYW, a local stale replica can continue serving almost all queries locally while selectively incorporating fresh versions of only the narrow set of writes made by the requesting user ("your" writes).

## 2. The Ticket Abstraction and Ticket-Inclusive Reads

FlightTracker introduces **Tickets** -- encapsulated, extensible metadata structures that summarize a user's recent write set across service boundaries.

- **Encapsulation**: Clients and intermediary services that do not need to inspect Ticket internals treat them as opaque tokens, while storage engines that mint Tickets or execute Ticket-inclusive reads inspect them through language bindings and utility libraries.
- **Query Attachment**: Data store clients attach the user's Ticket to outgoing read queries. Each query-serving component is responsible for ensuring that all writes represented in the Ticket (or newer versions of the same data) are reflected in the result.
- **Common Case vs. Consistency Miss**: When a local cache (e.g., TAO) is unaffected by the attached Ticket, it returns a fast local cache hit. On a **consistency miss** -- where local cached state does not yet include a write listed in the Ticket -- the cache or client library resolves freshness via upstream fetches, merging fresh edges/records into the local result, read repair, or retries.

## 3. Cross-Scope Compaction Tradeoffs

Because Tickets travel with requests and are stored per user session, unbounded write-set growth would inflate network and storage overhead. FlightTracker supports **cross-scope compaction**, replacing an explicit list of individual write entries (for example, `W3, W4, ..., W100`) with a coarser watermark such as `shardX: txn_id -> 8985`.

- **Size vs. Locality Tradeoff**: Compaction shrinks Ticket payload size, but because a compacted shard-level watermark semantically encodes a larger superset of writes (all writes on `shardX` up to `txn_id 8985`), local replicas are less likely to satisfy the Ticket without falling back upstream.

## 4. Operational Invariants for Spec-Gen Tooling

- Treat consistency tokens/Tickets as opaque at application boundaries; only storage-layer adapters should mint, merge, or compact scope-specific watermarks.
- Monitor consistency-miss rates alongside Ticket byte sizes so compaction thresholds do not inadvertently degrade local cache hit ratios during replication lag spikes.
- **Citation**: Xiao Shi, Scott Pruett, Kevin Doherty, Jinyu Han, Dmitri Petrov, Jim Carrig, John Hugg, and Nathan Bronson, *FlightTracker: Consistency across Read-Optimized Online Stores at Facebook*, 14th USENIX Symposium on Operating Systems Design and Implementation (OSDI '20), pp. 407--423.
