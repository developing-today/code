# Research Supplement: Ivy -- Memory Coherence in Shared Virtual Memory Systems (1989)

- **Batch**: `21513-b365` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A484`-`A486`)
- **Issues**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: K. Li and P. Hudak, _Memory Coherence in Shared Virtual Memory Systems_, ACM Transactions on Computer Systems 7(4):321-359 (November 1989) -- https://web.eecs.umich.edu/~mosharaf/Readings/Memory-Coherence.pdf

## 1. Page-Based Distributed Shared Memory and Strict Coherence (A484)

Ivy (Integrated shared Virtual memory at Yale) provides a single coherent virtual address space across a loosely coupled distributed-memory multiprocessor using standard VM page-fault hardware:

- **Memory Mapping Manager**: Each processor treats its local physical memory as a cache of the global virtual address space, partitioned into fixed-size pages (e.g., 1 KB, balancing network packet overhead against false-sharing contention).
- **Coherence Definition & Page Protection**: Memory is coherent iff every read returns the value written by the most recent write to that address. Read-only pages may be replicated across multiple nodes simultaneously; any write to a non-owned or read-only page traps via a hardware page fault into the coherence handler.
- **Single-Writer / Multiple-Reader Invalidation**: On a write fault, the faulting node acquires exclusive page ownership and invalidates all cached read-only copies (`copy_set`) on other processors before resuming the write instruction.

## 2. Centralized vs. Dynamic Distributed Manager Algorithms (A485)

Li and Hudak classify coherence managers by how page ownership and synchronization are tracked:

- **Centralized Manager & Improved Centralized Manager**: A single manager tracks the `owner` of every page. Moving page-level lock synchronization from the central manager to individual page owners eliminates confirmation round-trips to the manager, though the manager can still bottleneck at scale.
- **Fixed Distributed Manager**: Partitions the page table statically across processors via a hash/modulo function, removing the single-node bottleneck while retaining deterministic 2-hop lookups.
- **Dynamic Distributed Manager (Probable Owner Chains)**: Eliminates a centralized owner table by storing a `prob_owner` hint per page in each node's local page table (`PTable`). On a page fault, requests follow `prob_owner` forwarding pointers until reaching the true owner; replies update `prob_owner` along the path (achieving amortized `O(log N)` / `O(1)` hops via path compression).

## 3. Spec-Gen Invariants and Test Targets (A486)

- **Coherence & Ownership Protocol Test Targets**:
  1. Verify a write fault on a replicated read-only page invalidates every node in `copy_set` and revokes their read permissions before the new owner commits the write.
  2. Verify at most one processor holds write permission (`owner` with empty `copy_set`) for any given page at any instant.
  3. Verify `prob_owner` forwarding in the dynamic distributed manager never forms a cycle and always terminates at the true current owner even under concurrent write faults.
  4. Verify local reads on a resident read-only page incur zero network messages and execute at native local memory speed.
- **Primary Source**: K. Li and P. Hudak, _Memory Coherence in Shared Virtual Memory Systems_, ACM Transactions on Computer Systems 7(4):321-359 (November 1989) -- https://web.eecs.umich.edu/~mosharaf/Readings/Memory-Coherence.pdf
