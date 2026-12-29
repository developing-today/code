# Research Supplement: MillWheel (PVLDB 2013) -- Low Watermarks, State & Exactly-Once Delivery

- **Batch**: `21513-b160` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A211`-`A213`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [MillWheel: Fault-Tolerant Stream Processing at Internet Scale](http://www.vldb.org/pvldb/vol6/p1033-akidau.pdf) (Tyler Akidau et al., Proceedings of the VLDB Endowment, Vol. 6, No. 11, pp. 1033-1044, August 2013), focusing on MillWheel's computation graph model, recursive low watermarks, and how it runs non-idempotent user code with exactly-once semantics.

## 2. Computation Graph & Persistent Per-Key State (`A211`)

- **Directed graph of computations**: Data flows through a user-defined directed graph of distributed processes ("computations") with no system-intrinsic barriers between ingesting inputs and emitting output records, enabling low-latency streaming pipelines.
- **Integrated persistent state**: User code accesses persistent per-key state abstractions that are integrated directly into MillWheel's overall consistency model rather than bolted on as an external side store.

## 3. Recursive Low Watermarks (`A212`)

- **Event-time progress bound**: The low watermark for a computation provides a bound on the timestamps of future records arriving at that computation, enabling event-time windowing and timer triggers over out-of-order streams.
- **Recursive definition**: For a computation `A`, MillWheel defines:
  `low_watermark(A) = min(oldest work of A, low_watermark(C) : C outputs to A)`.
  When a computation has no upstream input streams, its low watermark equals its oldest work; external injectors seed initial low watermark values into the graph.

## 4. Fault Tolerance & Exactly-Once Delivery (`A213`)

- **Non-idempotent user code made safe**: MillWheel relieves computation authors from writing idempotent handlers by combining at-least-once retried deliveries with atomic deduplication and checkpointing.
- **Per-record delivery lifecycle**:
  1. Check incoming record against deduplication data from previous deliveries and discard duplicates.
  2. Execute user code, accumulating pending changes to timers, persistent state, and downstream productions.
  3. Commit the unique record ID alongside state modifications, timers, and pending downstream productions in a single atomic write (which may be coalesced across multiple records for throughput).
  4. ACK the upstream sender so it can free production resources, then send and retry pending downstream productions until ACKed.
- **Crash recovery**: If Computation `B` restarts after ACKing Computation `A` and before Computation `C` ACKs, `B` recovers the pending downstream production from its durable checkpoint and retries delivery to `C` without data loss.

## 5. Actionable Engineering Takeaways

1. **Bind deduplication IDs to the same atomic commit as state**: Separating dedup tracking from state writes reintroduces duplicate side effects on crash.
2. **Propagate watermarks monotonically across upstream fan-in**: Taking the minimum across all upstream producers prevents premature window closure when one shard lags.
3. **Coalesce checkpoints under load without breaking ACK ordering**: Never ACK an upstream delivery until its state mutation and downstream production intent are durable.

## 6. References

- [MillWheel: Fault-Tolerant Stream Processing at Internet Scale (PVLDB 2013, Vol. 6, No. 11)](http://www.vldb.org/pvldb/vol6/p1033-akidau.pdf)
