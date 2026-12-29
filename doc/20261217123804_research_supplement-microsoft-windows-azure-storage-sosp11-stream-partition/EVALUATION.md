# Evaluation: Layered Append-Only Extent Storage and Dynamic Range-Partition Splitting

Follow-up to issue #27280, beside the Windows Azure Storage (SOSP '11)
supplement in this directory. This note evaluates the WAS pattern for
the fleet's high-throughput stateful storage services. It is guidance
for the first service that needs it, not a description of a running
system: a code search on 2026-12-24 found no extent store, stream
layer, or range-partition splitter in this repo outside supplements.

## 1. The layered model, restated as obligations

WAS separates three concerns that are usually tangled together:

- Front ends are stateless: authentication, authorization, routing.
  They cache the partition map and forward each operation directly to
  the owning partition server. A stale map costs one redirect, never
  correctness.
- The partition layer owns consistency. Each object index is split
  into dynamic range partitions at partition-key boundaries, and each
  range partition is served by exactly one partition server at a
  time. Single ownership is what buys strong read-after-write
  consistency without distributed locking on the hot path.
- The stream layer owns durability. It is an append-only file system
  of extents, replicated three ways across fault and upgrade domains,
  with checksums on all stored data.

Adopting the pattern means accepting all three obligations. A service
that takes the append-only extents but keeps multi-writer partitions
has taken the cost (log-structured writes, compaction) without the
payoff (lock-free strong consistency).

## 2. Extents: sealing, committed length, bit-wise identity

- Appends to an open extent go to one primary extent node, which
  assigns the exact byte offset and forwards (offset, data) to the
  secondaries. Offsets are assigned once, by one node, in order.
- An append is acknowledged only when every replica has durably
  written that offset and every preceding offset. The committed
  length therefore advances monotonically and is a prefix property:
  anything below it is present, byte for byte, on every replica.
- Bit-wise identical replicas are the point, not a side effect. The
  partition layer stores (extent, offset) pointers and may read from
  any replica. If replicas could diverge in layout, every read would
  need replica-specific translation and the pointer scheme collapses.
- Sealing closes an extent to further appends. Sealed extents are
  immutable: they are concatenated, compacted, and garbage-collected
  as whole units, never edited in place. Compaction writes new
  extents and swaps pointers; it does not rewrite live data.
- Recovery is parallel by construction. Replicas sit on randomly
  chosen nodes in distinct fault domains, so re-replication after a
  node loss streams from many sources instead of one mirror partner.
  Mean time to repair, not replica count alone, is the availability
  budget: a second failure during a slow repair is the real risk.

## 3. Dynamic range-partition splitting under load and failure

- Splitting is load-driven, not size-driven alone. The partition
  master watches traffic per range and splits hot ranges at key
  boundaries, reassigning the pieces across partition servers. A
  small but hot range splits; a large cold range does not need to.
- A split is a metadata operation plus an ownership handoff, not a
  data copy: both halves keep pointing at the same extents. That is
  only true because the stream layer is below the partition layer.
  Any design where splitting copies data will split too late, under
  exactly the load that makes copying expensive.
- Failure behaviour follows from single ownership. If a partition
  server dies, its ranges are reassigned; the new owner replays the
  range's log and checkpoint from the stream layer. Writes for that
  range pause during reassignment; other ranges are unaffected.
  There is no split-brain writer because ownership transfer, not
  writer agreement, is the mechanism -- which means the ownership
  record itself must be consensus-backed and fenced by epoch, or a
  partitioned old owner can keep writing.
- Splitting has a floor. A single hot key cannot be split below key
  granularity; hot-key mitigation (caching, request coalescing,
  key salting where ordering allows) is a separate mechanism and
  must be designed separately, not assumed away by splitting.

## 4. Synchronous intra-cluster vs asynchronous cross-region

The two replication tiers protect against different failures and must
not be conflated:

- Intra-cluster extent replication is synchronous. It protects
  against disk, node, and rack loss with zero data loss, at the cost
  of write latency bounded by the slowest replica in the stamp.
  Because replicas are bit-wise identical, failover is a pointer
  change, not a reconciliation.
- Cross-region replication is asynchronous log shipping at the
  partition layer. It protects against stamp/region loss, at the
  cost of a bounded-but-nonzero data-loss window (the shipping lag)
  and no cross-region read-after-write guarantee. Adding WAN round
  trips to every write to close that window is a different product
  with a different latency budget; choose it explicitly or not at
  all.
- Recovery consequences differ accordingly. Intra-cluster recovery
  re-replicates extents and is invisible above the stream layer.
  Cross-region recovery promotes a lagging copy: the promotion point
  must be recorded, in-flight transactions past it are lost or
  replayed by clients, and clients must be told which. A runbook
  that does not state the loss window in seconds and in transactions
  is incomplete.

## 5. Applicability guidance for fleet services

Fits:

- High-throughput stateful services with a natural partition key,
  prefix-scan or range locality needs, and strong per-key
  consistency requirements (indexes, queues, metadata stores).
- Workloads where write volume is append-shaped or can be made so
  (logs, checkpoints, versioned objects), so sealing and compaction
  amortize.
- Services that can staff the operational surface: partition master,
  ownership fencing, compaction policy, re-replication bandwidth
  budgeting. This is a storage system, not a library.

Does not fit:

- Small state that a single replicated database already serves;
  the layering overhead buys nothing below the scale where one
  writer per range is the bottleneck.
- Workloads needing multi-key transactions across ranges as the
  common case; single ownership makes those the expensive path.
- Anything where the team cannot test failure behaviour (owner
  death mid-split, replica loss during repair, region promotion
  with lag) before production. The pattern's guarantees are exactly
  the ones that fail silently when untested.

Decision rule: adopt the full three-layer split, with consensus-
fenced ownership and a stated cross-region loss window, or use an
existing replicated store. Do not adopt extents alone.

Author: Felix lane BZ, 2026-12-24. Refs #27280, #21513, #18437,
#20785.
