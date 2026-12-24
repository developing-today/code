# Research Supplement: Ray (OSDI '18) -- Dynamic Task Graphs, Actors, & Sharded Control State

- **Batch**: `21513-b187` (`code-producer-seat`)
- **Track / Cells**: Track A (`A247`-`A249`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes [Ray: A Distributed Framework for Emerging AI Applications (USENIX OSDI '18)](https://www.usenix.org/system/files/osdi18-moritz.pdf) and the [University of Cambridge R244 Ray Systems Analysis](https://www.cl.cam.ac.uk/~ey204/teaching/ACS/R244_2022_2023/presentation/S2/RAY_Kian.pdf), detailing how Ray unifies simulation, training, and serving under a millisecond-latency dynamic execution engine.

## 2. Unifying Stateless Tasks and Stateful Actors (`A247`)

- **Dynamic task graphs with futures**: Remote functions (`@ray.remote`) execute on stateless workers over immutable objects and immediately return futures. Passing futures as arguments to subsequent remote calls encodes data dependencies dynamically without blocking on `ray.get()`.
- **Stateful actors**: Actors encapsulate mutable state (such as simulation environments or model weights) and execute invoked methods serially on the same process; actor handles can be passed across tasks and other actors.
- **Complementary trade-offs**: Stateless tasks provide fine-grained load balancing, object locality, and cheap lineage-based re-execution on failure, whereas stateful actors offer low overhead for frequent small state updates at the cost of coarser load balancing and checkpointing overhead.

## 3. System Layer: Sharded GCS & Bottom-Up Scheduling (`A248`)

- **Stateless components + sharded Global Control Store (GCS)**: Rather than embedding control metadata inside a single centralized master, Ray externalizes all system control state and lineage metadata into a sharded GCS, leaving schedulers and workers stateless so any component can restart cleanly.
- **Bottom-up distributed scheduler**: Tasks are submitted first to the node's local scheduler, which dispatches locally whenever resources and object locality permit, and escalates to a global scheduler only when local queues overload or remote resources are required -- supporting sub-millisecond latency and millions of tasks per second.

## 4. Shared-Memory Object Store & Lineage Reconstruction (`A249`)

- **Zero-copy local sharing**: Each node runs an in-memory distributed object store backed by shared memory so co-located workers and actors read immutable objects without serialization copies.
- **Lineage-based fault tolerance**: Because stateless remote functions are deterministic and side-effect free over immutable inputs, lost objects are reconstructed by replaying the recorded computation subgraph from available inputs in the GCS.

## 5. Actionable Engineering Takeaways

1. **Externalize control state into a sharded metadata store to keep schedulers stateless**: Decouples horizontal scheduler throughput from master failover complexity.
2. **Use local-first (bottom-up) scheduling for fine-grained heterogeneous tasks**: Avoids central-scheduler bottlenecks when tasks complete in milliseconds.
3. **Reserve actors for mutable state and keep pure compute in stateless tasks**: Preserves fine-grained load balancing and automatic lineage replay wherever state mutation is unnecessary.

## 6. References

- [Ray: A Distributed Framework for Emerging AI Applications (USENIX OSDI '18)](https://www.usenix.org/system/files/osdi18-moritz.pdf)
- [University of Cambridge R244: Ray System Layer & Lineage Architecture](https://www.cl.cam.ac.uk/~ey204/teaching/ACS/R244_2022_2023/presentation/S2/RAY_Kian.pdf)
