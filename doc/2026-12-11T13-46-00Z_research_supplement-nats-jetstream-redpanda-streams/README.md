# Supplement — `MessageStreamPort` Deep Dive: NATS JetStream, Redpanda & Log Compaction

- **Programme:** ID Research Fan-Out (`developing-today/code#18437`) — research-supplement workstream, tracked by `developing-today/code#21513` (under `developing-today/code#20785`)
- **Annotates:** Track B record, §1.2C (`MessageStreamPort`, `IDEA-0443`, `#10215` / `IDEA-0154`) — [`doc/2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md`](../2026-12-02T19-30-00Z_research_track-b-data-stores-blobs-journals/README.md)
- **Cells covered:** `B25`–`B27` (batch `21513-b19`)
- **Date (UTC):** `2026-12-11`
- **Method & citation discipline:** Every external claim cites a live-verified primary specification or canonical reference URL (all URLs in §5 verified HTTP 200 on `2026-12-11`). Inference is marked as inference. Strictly additive: edits no frozen track record, changes no inventory status, closes nothing.

## 1. Why this supplement exists

Track B §1.2C evaluates **NATS + JetStream (`#10215` / `IDEA-0154`)** and **Redpanda (`IDEA-0443`)** as optional replication spines and graph-change feeds behind `MessageStreamPort` for Shape 3 (community hubs) and Shape 4 (large multi-region deployments), while keeping Shape 1/2 local-first peers completely free of external brokers. This supplement grounds `MessageStreamPort`'s stream, consumer, and compaction contracts in five primary specifications.

## 2. NATS JetStream — lightweight Raft streams & subject routing (`B25`)

- **JetStream Streams (source S1):** Embeds a Raft-replicated persistence engine directly inside the single-binary `nats-server` (Apache-2.0 licensed, small RAM footprint). Streams capture messages matching hierarchical subject wildcards (e.g., `world.<id>.journal.*`), supporting retention limits by message count, byte size, age, or work-queue/interest policies, plus built-in Key-Value and Object Store buckets.
- **Push vs. Pull Consumers (source S2):** JetStream **pull consumers** let each downstream indexer or subscription fan-out worker fetch bounded batches (`batch=N`, `expires=T`) at its own pace with explicit `AckExplicit` / `MaxAckPending` backpressure — preventing slow graph indexers from overwhelming broker memory.

## 3. Redpanda & Kafka log compaction — high-throughput partitioned spines (`B26`)

- **Redpanda Architecture (source S3):** Implements the Kafka wire protocol on a C++ Seastar thread-per-core engine using **Raft** directly per partition (eliminating JVM GC pauses and ZooKeeper coordination). Designed for sustained multi-GB/s throughput on NVMe clusters, though heavier operationally and subject to source-available (BSL) licensing considerations compared to Apache-2.0 NATS.
- **Kafka Log Compaction (source S4):** Retains at least the **last known value for each message key** within a partitioned log while pruning superseded older updates, enabling a new replica to reconstruct current key-value state by scanning the compacted topic from offset 0.
- **Raft Consensus Guarantees (source S5):** Both JetStream streams and Redpanda partitions rely on Raft leader election and majority-quorum log replication, guaranteeing committed log prefixes survive minority node failures without split-brain writes.

## 4. `MessageStreamPort` selection guide for ID hosting shapes (`B27`)

| Hosting Shape                                 | Recommended `MessageStreamPort` Adapter              | Why It Fits                                                                | Source     |
| :-------------------------------------------- | :--------------------------------------------------- | :------------------------------------------------------------------------- | :--------- |
| **Shape 1 / 2 (Local / Friend P2P)**          | In-process channel + local journal (`no broker`)     | Zero external daemon; preserves local-first invariant                      | —          |
| **Shape 3 (Community Hub, 10–500 users)**     | Embedded or single-binary **NATS + JetStream**       | Apache-2.0, tiny footprint, subject wildcards + pull consumers             | S1, S2, S5 |
| **Shape 4 (Large Multi-Region Hub, 1,000s+)** | Clustered **NATS JetStream** or **Redpanda / Kafka** | Partitioned throughput, log compaction for state catch-up, Raft durability | S3, S4, S5 |

## 5. Primary sources (all live-verified HTTP 200 on `2026-12-11`)

- **S1:** NATS Documentation — _JetStream Concepts_: <https://docs.nats.io/nats-concepts/jetstream>
- **S2:** NATS Documentation — _JetStream Consumers_: <https://docs.nats.io/nats-concepts/jetstream/consumers>
- **S3:** Redpanda Documentation — _Redpanda Architecture_: <https://docs.redpanda.com/current/get-started/architecture/>
- **S4:** Apache Kafka Documentation — _Design & Log Compaction_: <https://kafka.apache.org/documentation/>
- **S5:** Raft Consensus Algorithm — _Official Reference_: <https://raft.github.io/>
  | Hosting Shape | Recommended `MessageStreamPort` Adapter | Why It Fits | Source |
  | :--- | :--- | :--- | :--- |
  | **Shape 1 / 2 (Local / Friend P2P)** | In-process channel + local journal (`no broker`) | Zero external daemon; preserves local-first invariant | — |
  | **Shape 3 (Community Hub, 10–500 users)** | Embedded or single-binary **NATS + JetStream** | Apache-2.0, tiny footprint, subject wildcards + pull consumers | S1, S2, S5 |
- **S1:** NATS Documentation — _JetStream Concepts_: <https://docs.nats.io/nats-concepts/jetstream>
- **S2:** NATS Documentation — _JetStream Consumers_: <https://docs.nats.io/nats-concepts/jetstream/consumers>
- **S3:** Redpanda Documentation — _Redpanda Architecture_: <https://docs.redpanda.com/current/get-started/architecture/>
- **S4:** Apache Kafka Documentation — _Design & Log Compaction_: <https://kafka.apache.org/documentation/>
- **S5:** Raft Consensus Algorithm — _Official Reference_: <https://raft.github.io/>
