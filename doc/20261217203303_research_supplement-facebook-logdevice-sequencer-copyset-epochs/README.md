# Facebook LogDevice: Non-Deterministic Placement, Sequencers, Copysets, and Epochs

- **Track / Cells**: Track A (`A418`-`A420`)
- **Batch**: `21513-b315` (`offset-producer-seat`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Primary Source**: <https://logdevice.io/docs/Concepts.html>
- **Companion Source**: <https://logdevice.io/docs/Writepath.html>

## 1. System Model and Non-Deterministic Placement

LogDevice is Facebook's distributed log store for persistent sequential record storage and delivery across hundreds of thousands of logs on direct-attached SSDs and HDDs:

- **Decoupled sequencing and storage**: Unlike primary-backup log systems that bind each partition to a fixed replica group, LogDevice uses **non-deterministic decentralized record placement**. Every append is routed through a log's active **sequencer**, which assigns a monotonically increasing Log Sequence Number (LSN) and replicates the record onto an dynamically chosen **copyset** of storage nodes drawn from the log's current **nodeset**.
- **Availability over strict causal consistency under partition**: Synchronous appends from a single `logdevice::Client` to the same log receive strictly monotonic LSNs, and all readers observe delivered records in identical LSN order. Under network partitions or node failures, LogDevice prioritizes write availability over cross-client causal consistency (while providing built-in data-loss detection that reports lost LSN ranges to readers). No cross-log LSN ordering is guaranteed.

## 2. Epochs, Nodesets, and Metadata Logs

Each LSN combines an **epoch number** and an **epoch-local sequence number (ESN)**:

- **Epoch activation**: When a node receives an `APPEND` and assumes the sequencer role for a log, it fetches the next epoch number and replication configuration (location scope, replication factor, and nodeset) from the **epoch store**.
- **Nodeset immutability per epoch**: A log's nodeset may only change on an epoch transition; modifying nodeset selection forces sequencer reactivation into a new epoch.
- **Metadata logs**: Every data log has a companion metadata log storing its historical epoch configurations so readers and recovery protocols know which nodesets hold records for each epoch range.

## 3. Write Path: Appender Waves, Graylisting, and Sliding Window

1. **Appender waves**: For each incoming `APPEND`, the sequencer spawns an **appender** state machine, selects a copyset satisfying the replication property from the epoch's nodeset, and sends `STORE` messages (a "wave").
2. **Fast failover on slow/failed storage nodes**: If any node fails to reply `STORED` within timeout, the appender **graylists** non-responsive nodes and **blacklists** nodes returning storage errors, then immediately launches a new wave with a fresh copyset avoiding degraded nodes -- keeping tail write latency low without waiting for cluster-wide reconfiguration.
3. **Pipelining and LNG**: Appenders execute concurrently inside a sequencer sliding window. LogDevice allows **out-of-order acknowledgements** to clients as soon as an individual appender completes replication, but the left edge of the window -- the **Last Known Good (LNG)** LSN -- only advances when the smallest in-flight LSN completes. If the window fills because the oldest appender cannot replicate, the sequencer rejects new writes with `SEQNOBUF`.

## 4. Relevance to Spec-Gen and Distributed Storage Verification

Modeling LogDevice's write path highlights several crisp formal invariants:

- LSN monotonicity within a sequencer epoch and epoch-store fencing across sequencer reactivations.
- Copyset placement constraints across failure domains (racks/regions) during wave retries with graylist/blacklist exclusion.
- Reader gap semantics: distinguishing benign holes (unacknowledged/aborted LSNs) from true data-loss ranges reported during epoch recovery.
