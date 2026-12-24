# Research Supplement: MIT Chord (SIGCOMM 2001) -- Scalable Peer-to-Peer Lookup Protocol

- **Batch**: `21513-b149` (`code-producer-seat`)
- **Track / Cells**: Track A (`A196`-`A198`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Stoica, Morris, Karger, Kaashoek, and Balakrishnan's [Chord: A Scalable Peer-to-peer Lookup Service for Internet Applications (ACM SIGCOMM 2001)](https://paperswelove.org/papers/chord-a-scalable-peer-to-peer-lookup-service-for-i-9848abab/) ([MIT PDOS Archive](https://pdos.csail.mit.edu/archive/_moved_to_git/pubs.html)), examining its single-operation DHT abstraction, finger-table routing, stabilization under churn, and explicit separation of lookup from data consistency.

## 2. Consistent Hashing and Finger Table Routing (`A196`)

Chord exposes a single core operation: given an $m$-bit key $k$, map $k$ onto its responsible node $\text{successor}(k)$ on an identifier circle modulo $2^m$:

- **Consistent hashing**: Both node identifiers (e.g., hash of IP/port) and keys are mapped onto the same $m$-bit ring. Adding or removing a node moves only $O(K/N)$ keys in expectation (with virtual nodes balancing load variance to $O(\log N)$).
- **Finger table**: Each node $n$ maintains up to $m$ routing entries where entry $i$ ($1 \le i \le m$) points to $\text{successor}((n + 2^{i-1}) \bmod 2^m)$.
- **Logarithmic lookup**: Routing forwards a query to the closest preceding finger in $n$'s table, halving the remaining clockwise distance to $k$ on each hop. With high probability, lookups complete in $O(\log N)$ messages while maintaining only $O(\log N)$ distinct routing entries per node.

## 3. Stabilization, Concurrency, and Fault Tolerance (`A197`)

- **Correctness vs. performance split**: Lookup **correctness** depends only on each node knowing its immediate `successor` pointer; finger tables are purely a performance optimization.
- **Periodic `stabilize()`**: Under concurrent joins, newly joined nodes initialize `successor` and let periodic `stabilize()` / `notify()` calls repair `predecessor` and `successor` pointers asynchronously, while `fix_fingers()` refreshes finger-table entries in the background.
- **Successor list of length $r = O(\log N)$**: To survive simultaneous node failures without breaking the ring, each node maintains its next $r$ successors. If the immediate successor fails, the node skips to the next live entry in its successor list; if every node fails independently with probability $p < 1/2$, the probability that all $r$ successors fail simultaneously is negligible.

## 4. Intentional Layer Separation and Design Boundaries (`A198`)

Chord intentionally omits authentication, caching, replication, naming, and application-level data consistency -- delegating those concerns to higher layers built above the lookup primitive. Production systems adopting Chord-style consistent rings (such as Dynamo, Cassandra, and distributed caches) must explicitly layer:

1. **Key replication across $R$ distinct physical failure domains** (not merely consecutive virtual nodes on the same host).
2. **Sybil / eclipse mitigation** (signed node certificates or admission control) because an unauthenticated peer choosing ring IDs can capture arbitrary key ranges.
3. **Churn-aware membership or gossip** when ring membership changes faster than periodic stabilization intervals.

## 5. Actionable Engineering & Lint Takeaways

1. **Separate ring-membership invariants from shortcut caches**: Design consistent-hash routers so degraded finger/shortcut tables degrade latency gracefully without violating key-ownership correctness.
2. **Enforce failure-domain diversity on successor/replica lists**: When selecting $R$ consecutive ring owners for replication, deduplicate by host/rack/AZ rather than raw virtual node ID.
3. **Require authenticated ring joins**: Never expose unauthenticated DHT join endpoints on untrusted networks without Sybil resistance.

## 6. References

- [Papers We Love: Chord (ACM SIGCOMM 2001)](https://paperswelove.org/papers/chord-a-scalable-peer-to-peer-lookup-service-for-i-9848abab/)
- [MIT PDOS Publications Archive (Chord SIGCOMM 2001)](https://pdos.csail.mit.edu/archive/_moved_to_git/pubs.html)
- [MIT PDOS: Robust and Efficient Data Management for a Distributed Hash Table](https://pdos.csail.mit.edu/papers/chord:cates-meng.pdf)
