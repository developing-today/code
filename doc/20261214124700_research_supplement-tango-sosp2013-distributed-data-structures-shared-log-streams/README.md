# Research Supplement: Tango (SOSP 2013) -- Distributed Data Structures Over a Shared Log

- **Batch**: `21513-b158` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A208`-`A210`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Balakrishnan et al., [Tango: Distributed Data Structures over a Shared Log (SOSP 2013 PDF)](https://www.microsoft.com/en-us/research/wp-content/uploads/2013/11/Tango.pdf) ([Microsoft Research publication page](https://www.microsoft.com/en-us/research/publication/tango-distributed-data-structures-over-a-shared-log/)), detailing how Tango layers strongly consistent, transactional in-memory metadata structures on top of the CORFU shared log using soft-state client views and stream-based layered partitioning.

## 2. Dual History / Soft-State View Architecture (`A208`)

In Tango, every distributed object (such as a map, tree, or register) exists in two distinct forms:

- **Durable history**: An ordered sequence of update records stored persistently in the underlying CORFU shared log. The shared log _is_ the authoritative object.
- **Soft-state client views**: Full or partial in-memory representations instantiated on application servers by replaying the shared log forward. A client mutates an object by appending an update record to the shared log and reads by synchronizing its local view with the log tail.
- **Crash isolation**: Because views are purely soft state and the CORFU sequencer itself holds only a recoverable 64-bit tail integer, crashing a Tango client leaves no corrupted durability state or stuck locks behind.

## 3. Optimistic Cross-Object Transactions (`A209`)

Tango supports strongly consistent transactions spanning multiple distributed objects without two-phase commit:

- **`BeginTX` / `EndTX` lifecycle**: `BeginTX` opens a thread-local transaction context that records read versions and buffers writes; `EndTX` appends a single speculative commit record to the shared log and plays the log forward to that offset.
- **Deterministic commit/abort decision**: Every client observing the log reaches the same commit-or-abort decision by checking whether any read version was invalidated by an earlier committed entry in the total log order before the commit record's offset.

## 4. Layered Partitioning via CORFU Streams (`A210`)

- **Multiplexing without full-log replay**: If every client had to replay the entire global log, single-client CPU and network bandwidth would bottleneck the system.
- **Per-object streams**: Tango assigns each object its own dedicated stream within the CORFU shared log so clients selectively read only the log entries belonging to objects they host, while preserving the shared log's global total order for cross-object transactions.

## 5. Actionable Engineering & Lint Takeaways

1. **Separate durable log state from rebuildable in-memory views**: Treating views as disposable projections simplifies failover, scaling, and client crash recovery.
2. **Use total-order speculative commit records for cross-object consistency**: Deterministic log-replay validation avoids distributed lock holders that stall on client crashes.
3. **Partition replay bandwidth with stream backpointers**: Ensure readers only fetch entries for subscribed streams rather than scanning unrelated log traffic.

## 6. References

- [Balakrishnan et al., Tango: Distributed Data Structures over a Shared Log (SOSP 2013 PDF)](https://www.microsoft.com/en-us/research/wp-content/uploads/2013/11/Tango.pdf)
- [Microsoft Research: Tango Publication Page](https://www.microsoft.com/en-us/research/publication/tango-distributed-data-structures-over-a-shared-log/)
- **Durable history**: An ordered sequence of update records stored persistently in the underlying CORFU shared log. The shared log *is* the authoritative object.
