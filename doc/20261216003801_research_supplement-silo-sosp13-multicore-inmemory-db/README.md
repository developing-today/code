# Silo: Speedy Transactions in Multicore In-Memory Databases (Tu et al., SOSP 2013)

- **Refs**: `#21513`, `#18437`, `#20785`
- **Track**: Track A (`A304`-`A306`)
- **Batch**: `21513-b230` (`offset-producer-seat`)
- **Status**: Additive research supplement (`compiled_by_producer: false`)

## 1. Motivation and Performance Profile

Traditional database concurrency control (centralized lock tables, global timestamp counters, and single-threaded log buffers) creates severe cache-line bouncing on modern multicore servers once working sets fit in main memory. Silo (Tu, Zheng, Kohler, Liskov, Madden; SOSP 2013; DOI `10.1145/2517349.2522713`) eliminates centralized contention points to achieve nearly 700,000 TPC-C transactions per second on a 32-core machine with near-linear core scaling.

## 2. Epochs and 64-Bit Transaction IDs (TIDs)

- **Global Epoch `E` (Section 4.1)**: A single global epoch counter `E` advances periodically (every 40 ms in Silo's implementation) without locking. Because `E` changes rarely relative to transaction duration, worker cores keep `E` hot in shared L1/L2 cache while using epoch boundaries for serializable recovery, garbage collection, and read-only snapshots.
- **64-Bit TID Layout (Section 4.2)**: Every record stores a single 64-bit TID word combining:
  - High bits: commit epoch number (`epoch(tid)`).
  - Middle bits: intra-epoch transaction differentiator.
  - Low 3 bits: status flags, including the record's write lock bit.
- Because the version number and lock bit live in the same 64-bit word, releasing the lock and publishing the new TID happens in a single atomic store with zero extra memory writes.

## 3. Three-Phase OCC Commit Protocol

During execution, transactions read records without acquiring locks (recording observed TIDs in a read set) and buffer writes locally (write set). At commit:

1. **Phase 1 (Lock Write Set)**: Acquire locks on all records in the write set (in deterministic order to prevent deadlock).
2. **Phase 2 (Validate Read Set)**: Verify that every record in the read set still has the exact same TID observed during execution and is not locked by another transaction (also validating node versions for phantom prevention). Abort and release locks on any mismatch.
3. **Phase 3 (Compute TID, Write, Release)**: Choose a commit TID strictly greater than the current global epoch `E`, all read-set TIDs, and all overwritten write-set TIDs; apply buffered writes and atomically write the new TID while clearing the lock bit.

Because all write locks are held across read-set validation, the protocol guarantees **strict serializability** without a centralized timestamp oracle.

## 4. Snapshots and Epoch-Based Redo Logging

- **Read-Only Snapshots**: When modifying or deleting a record `r` in Phase 3, Silo compares `snap(epoch(r.tid))` and `snap(E)`. If equal, the record is overwritten in place; otherwise, the prior version is preserved for active snapshot readers.
- **Record-Level Redo Logging and Durable Epoch `D`**: Workers write record-level redo logs exclusively (no undo or operation logs) to per-logger buffers. A background thread computes the global durable epoch `D = min(d_l)` across loggers; workers acknowledge client commits once their transaction's epoch is `<= D`.

## 5. Key Design Takeaways

1. Packing lock bits and version numbers into a single 64-bit TID avoids separate lock-table cache misses and makes lock release + version publication atomic.
2. Decoupling coarse-grained global epochs (40 ms) from per-transaction TID generation eliminates the global timestamp bottleneck while still supporting serializable group commit and GC.
3. Shared-memory OCC with read-only snapshot isolation outperforms static partitioning under high cross-partition contention and skew.

## 6. Primary Sources

- Tu et al., "Speedy Transactions in Multicore In-Memory Databases" (SOSP 2013): https://wzheng.github.io/silo.pdf
