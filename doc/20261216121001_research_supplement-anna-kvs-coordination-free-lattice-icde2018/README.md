# Anna: A KVS For Any Scale (Wu et al., ICDE 2018)

- **Batch**: `21513-b250` (`Track A`, cells `A331`-`A333`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Sources**:
  - Chenggang Wu, Jose M. Faleiro, Yihan Lin, Joseph M. Hellerstein, "Anna: A KVS For Any Scale", IEEE ICDE 2018: https://dsf.berkeley.edu/jmh/papers/anna_ieee18.pdf
  - Follow-on tiered cloud storage paper ("Eliminating Boundaries in Cloud Storage with Anna"): https://arxiv.org/html/1809.00089v1
  - The Morning Paper technical walkthrough: https://blog.acolyer.org/2018/03/27/anna-a-kvs-for-any-scale/

## 1. Core Thesis: Uniform Coordination-Free Design Across Scales

Traditional key-value stores suffer severe performance degradation under high contention when scaled across multi-core servers or geo-distributed clusters because shared-memory synchronization (locks, latches, cache-line bouncing, and even lock-free CAS retries) and distributed consensus protocols serialize hot-key updates.

Anna (UC Berkeley RISELab, ICDE 2018) demonstrates a single uniform architecture that scales smoothly from a single multi-core server to geo-replicated clusters using two primitives:

1. **Shared-nothing coordination-free actors**: Each worker thread is pinned to a distinct CPU core (never exceeding available cores), owns private state, and communicates exclusively via asynchronous message passing (ZeroMQ intra-process within a node, Protocol Buffers over TCP across nodes).
2. **Bounded join-semilattice state composition**: All mutable state is stored in lattice data structures whose merge operator (`least upper bound`) is **Associative, Commutative, and Idempotent (ACI)** with a bottom element.

## 2. Lattice Composition & Consistency Spectrum

Because lattice merges satisfy ACI properties, replicas converge to the exact same state regardless of message reordering, duplication, or network delay:

- **`MapLattice` template**: Each actor's private key-value store is a C++ template `MapLattice<Key, ValueLattice>`. Incoming `PUT` updates merge directly into the local `MapLattice` by taking the union of key sets and merging colliding keys via their `ValueLattice` merge operator.
- **Composable consistency in ~2,000 LOC**: By swapping or composing the `ValueLattice` type (without changing the core actor loop or adding coordination), Anna implements the full spectrum of coordination-free consistency models -- from simple eventual consistency (ad hoc merge) to causal consistency, monotonic reads/writes, read-your-writes, PRAM, item-cut isolation, and read-committed transactions.

## 3. Replication, Merge-at-Sender Multicast & Garbage Collection

- **Two-level hash rings**: A global hash ring (`G`) maps keys to nodes in a tier, and a local hash ring (`L`) maps keys to worker threads within a node. Hot keys can be selectively replicated across multiple cores and nodes so reads and writes proceed locally without cross-core locking.
- **Off-critical-path multicast with merge-at-sender**: Periodic asynchronous gossip/multicast propagates updates among replicas outside the request critical path. Exploiting lattice associativity, if a hot key `k` receives updates `{u1, u2, ..., un}` before the next multicast interval, the actor merges them locally and transmits only a single coalesced lattice state. `GET` staleness is bounded by the configurable multicast period.
- **Vector-clock tombstone reclamation**: To safely free heap memory on `DELETE`, actors retain tombstones until the `DELETE` timestamp dominates the key's current timestamp, and each actor tracks a vector clock of the latest timestamps heard from all actors (updated during multicast) before reclaiming memory.

## 4. Key Evaluation Takeaways & Design Lessons

- **High-contention multi-core scaling**: Replicating hot keys across shared-nothing actors allows Anna to outperform Redis Cluster significantly under skewed workloads while matching Redis Cluster under low contention.
- **Distributed throughput**: Using all 32 cores per node without shared-memory lock contention, Anna outperforms Cassandra by up to 10x in distributed benchmarks.
- **Lesson for distributed systems engineering**: Treating intra-node multi-core communication identically to inter-node distributed messaging -- combined with ACI lattice state -- eliminates whole classes of concurrency bottlenecks while keeping the implementation compact and dynamically reconfigurable.
