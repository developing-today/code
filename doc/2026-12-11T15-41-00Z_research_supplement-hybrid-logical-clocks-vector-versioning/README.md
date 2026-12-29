# Research Supplement: Hybrid Logical Clocks, Vector Clocks, and Dotted Version Vectors (Track H: H25-H27)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track H (H25 Hybrid Logical Clocks and bounded drift, H26 Vector Clocks and Dotted Version Vectors for sibling pruning, H27 CockroachDB HLC read-uncertainty windows)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Distributed local-first nodes and relays need compact timestamps that preserve causal ordering without requiring GPS/atomic clocks or unbounded actor-ID growth:

1. How do Hybrid Logical Clocks (HLC) combine physical wall-clock time with a logical counter in a fixed-size timestamp?
2. How do Dotted Version Vectors (DVV) prevent false conflicts ("sibling explosion") compared to classic per-object vector clocks when clients write concurrently?
3. How does CockroachDB use HLC maximum-offset bounds to guarantee consistent snapshot reads across commodity NTP-synchronized nodes?

## 2. Primary Source Findings

### 2.1 Hybrid Logical Clocks (H25)

Kulkarni et al. define Hybrid Logical Clocks as a tuple `(l, c)` combining the maximum observed physical time `l` with a bounded logical counter `c` (see [Logical Physical Clocks and Consistent Snapshots](https://cse.buffalo.edu/tech-reports/2014-04.pdf)).

- **Constant 64-bit or 96-bit footprint**: Unlike vector clocks whose size grows linearly with the number of replicas, an HLC fits in a compact fixed-width timestamp suitable for journal headers and index keys.
- **One-way causality**: If event A causally precedes event B (`A -> B`), then `HLC(A) < HLC(B)`. HLCs remain closely tethered to physical wall-clock time (NTP) so time-range queries ("as of timestamp T") map naturally to HLC prefixes.
- **Drift guard**: Nodes reject or pause incoming messages whose physical component exceeds local physical time by more than a configured maximum clock offset (`max_offset`), preventing a single misconfigured clock from dragging the entire cluster far into the future.

### 2.2 Vector Clocks and Dotted Version Vectors (H26)

Classic Vector Clocks track one counter per node to detect concurrent updates accurately, but their size grows with actor count and naive client-ID assignment causes unnecessary sibling accumulation (see [Vector Clock Overview](https://en.wikipedia.org/wiki/Vector_clock)).

Dotted Version Vectors (DVV) solve sibling explosion in replicated key-value stores by pairing a summary version vector (covering all causally dominated writes) with a single _dot_ `(server_id, counter)` identifying the specific new update (see [Dotted Version Vectors: Logical Clocks for Optimistic Replication](https://arxiv.org/abs/1011.5808)).

- **Server-side actor bounding**: Because counters are assigned per coordinating node rather than per ephemeral client, the vector size stays bounded by active replicas instead of total clients.
- **Exact concurrency detection**: A client submits its read context alongside a write; the server merges causally older siblings automatically and preserves siblings only for genuinely concurrent writes.

### 2.3 CockroachDB HLC Uncertainty Windows (H27)

CockroachDB runs HLCs over commodity NTP-synced nodes without specialized TrueTime hardware (see [Living Without Atomic Clocks](https://www.cockroachlabs.com/blog/living-without-atomic-clocks/) and [CockroachDB Repository](https://github.com/cockroachdb/cockroach)).

- **Read-restart uncertainty**: When a read transaction encounters a value written within `[read_ts, read_ts + max_offset]`, it cannot be sure whether that write happened before or after the read in real time; the transaction advances its read timestamp and retries.
- **Operational trade-off**: Tighter `max_offset` bounds reduce retry windows but increase sensitivity to NTP clock jumps; nodes shut down safely if local clock skew exceeds the configured threshold.

## 3. Comparative Summary

| Clock / Versioning Model    | Metadata Size           | Exact Concurrency Detection         | Wall-Clock Alignment           | Best Fit in ID                                               |
| --------------------------- | ----------------------- | ----------------------------------- | ------------------------------ | ------------------------------------------------------------ |
| Hybrid Logical Clock (HLC)  | Fixed (64-96 bits)      | No (total order; one-way causality) | High (bounded by `max_offset`) | Journal entry ordering, time-range indexes, LWW tie-breaking |
| Classic Vector Clock        | O(number of writers)    | Yes                                 | None                           | Small fixed-membership replica sets                          |
| Dotted Version Vector (DVV) | O(active nodes) + 1 dot | Yes (without sibling explosion)     | None                           | Multi-client optimistic KV conflict resolution               |

## 4. Design Takeaways for ID

1. **Use HLCs for compact, sortable journal timestamps**: Pairing physical milliseconds with a logical counter and node-ID tie-breaker gives ID globally sortable event IDs that stay close to human wall-clock time.
2. **Enforce an explicit `max_offset` drift cap on incoming sync envelopes**: Rejecting or quarantining far-future HLC timestamps protects local workspaces from broken peer clocks.
3. **Reserve explicit causal frontiers (DAG heads or DVVs) for merge semantics**: HLCs provide convenient total ordering and time-travel indexing, while hash-linked frontiers or DVVs capture true causal concurrency.

## 5. References

1. [Logical Physical Clocks and Consistent Snapshots (HLC Paper)](https://cse.buffalo.edu/tech-reports/2014-04.pdf)
2. [Dotted Version Vectors: Logical Clocks for Optimistic Replication](https://arxiv.org/abs/1011.5808)
3. [Vector Clock Overview](https://en.wikipedia.org/wiki/Vector_clock)
4. [Living Without Atomic Clocks (Cockroach Labs)](https://www.cockroachlabs.com/blog/living-without-atomic-clocks/)
5. [CockroachDB Repository](https://github.com/cockroachdb/cockroach)
   Dotted Version Vectors (DVV) solve sibling explosion in replicated key-value stores by pairing a summary version vector (covering all causally dominated writes) with a single _dot_ `(server_id, counter)` identifying the specific new update (see [Dotted Version Vectors: Logical Clocks for Optimistic Replication](https://arxiv.org/abs/1011.5808)).
   | Clock / Versioning Model | Metadata Size | Exact Concurrency Detection | Wall-Clock Alignment | Best Fit in ID |
   | --- | --- | --- | --- | --- |
   | Hybrid Logical Clock (HLC) | Fixed (64-96 bits) | No (total order; one-way causality) | High (bounded by `max_offset`) | Journal entry ordering, time-range indexes, LWW tie-breaking |
   | Classic Vector Clock | O(number of writers) | Yes | None | Small fixed-membership replica sets |
   | Dotted Version Vector (DVV) | O(active nodes) + 1 dot | Yes (without sibling explosion) | None | Multi-client optimistic KV conflict resolution |
