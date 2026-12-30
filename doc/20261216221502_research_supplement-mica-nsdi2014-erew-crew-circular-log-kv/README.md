# MICA (NSDI 2014): A Holistic Approach to Fast In-Memory Key-Value Storage

- **Track / Cells**: Track A (`A358`-`A360`)
- **Batch**: `21513-b270`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## Overview

**MICA** (_A Holistic Approach to Fast In-Memory Key-Value Storage_, USENIX NSDI 2014; Hyeontaek Lim, Dongsu Han, David G. Andersen, and Michael Kaminsky) demonstrates that achieving tens of millions of operations per second on a single commodity multi-core server requires co-designing **parallel data access**, **network request direction**, and **memory/index data structures** holistically rather than optimizing each layer in isolation.

## Parallel Data Access Modes: EREW, CREW, and CRCW

MICA classifies multi-core key-value partition access into three concurrency models and evaluates their trade-offs under uniform vs. skewed workloads:

1. **EREW (Exclusive Read, Exclusive Write)**:
   - Each key partition is strictly owned by a single CPU core for both reads and writes, eliminating cross-core cache-line bouncing and lock contention entirely.
   - Delivers peak scalability on uniform or moderately skewed workloads, but can suffer load imbalance under extreme hot-key skew.
2. **CREW (Concurrent Read, Exclusive Write)**:
   - Writes remain partitioned to a single owner core per partition, while any core may execute concurrent reads (synchronized via lightweight optimistic version counters rather than exclusive locks).
   - Preserves high write throughput while letting read-heavy hot keys scale across all cores without overloading a single partition owner.
3. **CRCW (Concurrent Read, Concurrent Write)**:
   - Allows any core to read or write any partition using fine-grained locking/synchronization; MICA's end-to-end evaluation shows CRCW performs worse than EREW and CREW due to cross-core coherence traffic and synchronization overhead.

## Partition Data Structures: Circular Log and Lossy Concurrent Hash Index

Rather than using a general-purpose memory allocator (such as slab allocation with complex freelist locking) and an exact chained hash table, each MICA partition pairs two cache-friendly structures designed for cache workloads:

- **Circular Log (FIFO Eviction)**:
  - Stores key-value items sequentially in a ring buffer, turning allocation and eviction into simple head/tail pointer advances with minimal fragmentation and strong spatial locality.
  - Exploits the **lossy** cache semantics of in-memory key-value stores (evicting old entries at the tail is safe and expected).
- **Lossy Concurrent Hash Index**:
  - Uses fixed-size, cache-line-aligned set-associative hash buckets storing compact key tags and offsets into the circular log.
  - On bucket overflow, MICA evicts an existing slot directly instead of chaining linked-list nodes, guaranteeing bounded O(1) memory accesses per lookup and avoiding pointer-chasing cache misses.

## Holistic Network-to-Core Steering

To keep EREW/CREW partitioning effective end-to-end, MICA bypasses the kernel network stack (via user-space packet I/O) and uses client-assisted request metadata so NIC hardware queues steer each incoming key-value request directly to the CPU core that owns (or serves) that partition, avoiding inter-core software queuing.

## Primary Sources

- [MICA: A Holistic Approach to Fast In-Memory Key-Value Storage (USENIX NSDI 2014 PDF)](https://files.usenix.org/s3fs-public/cdn/nsdi14-paper-lim.pdf)
  **MICA** (_A Holistic Approach to Fast In-Memory Key-Value Storage_, USENIX NSDI 2014; Hyeontaek Lim, Dongsu Han, David G. Andersen, and Michael Kaminsky) demonstrates that achieving tens of millions of operations per second on a single commodity multi-core server requires co-designing **parallel data access**, **network request direction**, and **memory/index data structures** holistically rather than optimizing each layer in isolation.
