# Research Supplement: Resilient Distributed Datasets (RDDs, NSDI '12) -- Lineage & Stage Pipelining

- **Batch**: `21513-b189` (`code-producer-seat`)
- **Track / Cells**: Track A (`A250`-`A252`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Resilient Distributed Datasets: A Fault-Tolerant Abstraction for In-Memory Cluster Computing (USENIX NSDI '12)](https://www.usenix.org/system/files/conference/nsdi12/nsdi12-final138.pdf) and its [USENIX NSDI '12 presentation record](https://www.usenix.org/conference/nsdi12/technical-sessions/presentation/zaharia) by Zaharia et al., detailing how Spark achieves fault-tolerant in-memory cluster computing without replicating mutable state across the network.

## 2. Immutable Partitioned Collections & Lineage Recovery (`A250`)

- **Coarse-grained deterministic transformations**: An RDD is a read-only, partitioned collection of records created strictly through deterministic coarse-grained operations (such as `map`, `filter`, and `join`) over either stable storage or other RDDs.
- **Lineage instead of data replication**: Rather than checkpointing or replicating gigabytes of in-memory data across nodes as Distributed Shared Memory (DSM) systems must for fine-grained writes, Spark logs the transformation graph (_lineage_) that produced each RDD. If a worker fails and loses a partition, the scheduler recomputes only the missing partition from its parent RDDs or stable storage.
- **Clean straggler mitigation**: Because RDD partitions are immutable, launching speculative backup tasks on slow nodes never causes concurrent write interference -- unlike DSM, where two copies of a task updating shared memory locations conflict.

## 3. Unified Five-Part RDD Interface (`A251`)

- **Minimal abstraction for general schedulers**: Spark represents every RDD -- whether backed by HDFS files, shuffled partitions, or cached memory -- through a single five-part interface:
  1. A list of atomic **partitions** (`splits`).
  2. A list of **dependencies** on parent RDDs.
  3. A **compute function** producing a partition's records from its parents.
  4. Optional metadata describing the **partitioning scheme** (e.g., hash-partitioned).
  5. Optional **preferred locations** (data locality hints) for each partition.
- **Lazy evaluation**: Transformations only construct lineage descriptors; materialization happens only when the driver invokes an **action** (such as `reduce` or `count`), enabling cross-operator optimization.

## 4. Narrow vs Wide Dependencies & Stage Pipelining (`A252`)

- **Stage boundary construction**: When executing an action on a target RDD, the DAG scheduler walks backward through its lineage and splits execution into **stages** at **wide dependencies** (shuffle boundaries where each child partition depends on multiple parent partitions, such as `groupByKey` or un-co-partitioned `join`).
- **In-memory pipelining**: Within each stage, consecutive **narrow transformations** (where each parent partition is consumed by at most one child partition, such as `map` followed by `filter`) are pipelined together in a single pass per partition without intermediate materialization. If an upstream persistent RDD is already cached in RAM, the scheduler short-circuits and starts directly from the cached stage.

## 5. Actionable Engineering Takeaways

1. **Trade fine-grained mutable writes for coarse-grained immutable lineage in batch/iterative analytics**: Eliminates network replication overhead during normal execution while enabling fast partition-level recovery and safe speculative backup tasks.
2. **Co-partition datasets before repeated joins**: Converts wide shuffle dependencies into narrow dependencies so the scheduler can pipeline transformations locally without network shuffles.
3. **Checkpoint long iterative lineages periodically**: Bounds worst-case recomputation latency when wide dependencies accumulate across many iterations (such as graph algorithms or gradient descent).

## 6. References

- [USENIX NSDI '12 Paper: Resilient Distributed Datasets: A Fault-Tolerant Abstraction for In-Memory Cluster Computing](https://www.usenix.org/system/files/conference/nsdi12/nsdi12-final138.pdf)
- [USENIX NSDI '12 Presentation Page: Zaharia et al.](https://www.usenix.org/conference/nsdi12/technical-sessions/presentation/zaharia)
- **Lineage instead of data replication**: Rather than checkpointing or replicating gigabytes of in-memory data across nodes as Distributed Shared Memory (DSM) systems must for fine-grained writes, Spark logs the transformation graph (*lineage*) that produced each RDD. If a worker fails and loses a partition, the scheduler recomputes only the missing partition from its parent RDDs or stable storage.
