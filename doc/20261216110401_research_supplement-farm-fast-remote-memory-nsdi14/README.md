# Research Supplement: FaRM -- Fast Remote Memory (NSDI 2014)

- **Batch**: `21513-b248` (`code-producer-seat`)
- **Track / Cells**: Track A (`A328`-`A330`)
- **Refs**: `#21513`, `#18437`, `#20785`

## Overview

FaRM (Fast Remote Memory, Dragojevic, Narayanan, Hodson, and Castro, Microsoft Research, USENIX NSDI 2014) is a main-memory distributed computing platform that exposes cluster DRAM as a global shared address space over Remote Direct Memory Access (RDMA). By bypassing remote kernels and CPUs for data reads and using RDMA writes into remote ring buffers for messaging, FaRM delivers an order-of-magnitude latency and throughput improvement over TCP/IP main-memory stores.

On a 20-machine cluster over 40 Gbps Ethernet, FaRM achieved 167 million key-value lookups per second at 31 microseconds latency.

## Core Mechanisms

1. **Strictly Serializable ACID Transactions**:
   - Applications allocate, read, write, and free objects with location transparency inside transaction contexts.
2. **One-Sided RDMA Lock-Free Reads**:
   - Bracketed by `lockFreeStart` / `lockFreeEnd`, lock-free read-only operations execute with a single one-sided RDMA read and remain strictly serializable with concurrent transactions.
   - To detect torn reads without remote CPU involvement, FaRM embeds 16-bit per-cache-line version numbers in object layouts; the client verifies that all cache-line versions match and that the read did not exceed lease bounds.
3. **Collocation & Function Shipping**:
   - Related objects can be collocated in the same memory region, and updates/inserts/removes can ship operations to the owning machine to turn distributed transactions into fast single-machine transactions.
4. **RDMA-Friendly Hopscotch Hash Table**:
   - FaRM combines hopscotch hashing with chaining and bucket associativity so small-object lookups average 1.04 RDMA reads even at 90% table occupancy.

## Engineering Takeaways

- **Cache-Line Versioning for One-Sided Reads**: One-sided RDMA reads bypass the target CPU's synchronization, so layout-level per-cache-line version checks are essential to detect concurrent writes cheaply.
- **Hybrid Access Model**: Combining one-sided RDMA reads for read-heavy hot paths with collocated function shipping for writes avoids the message amplification of general distributed locking.

## Primary Sources

- [USENIX NSDI 2014 -- FaRM: Fast Remote Memory](https://www.usenix.org/conference/nsdi14/technical-sessions/dragojevi%C4%87)
- [USENIX NSDI 2014 Paper PDF -- FaRM: Fast Remote Memory](https://files.usenix.org/s3fs-public/cdn/nsdi14-paper-dragojevic.pdf)
