# Research Supplement: Amazon DynamoDB (USENIX ATC 2022) -- Multi-Paxos, Request Routers & Global Admission Control

- **Batch**: `21513-b142` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A187`-`A189`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes Amazon DynamoDB's ten-year production architecture -- specifically leader-based Multi-Paxos replication groups, request-router metadata caching, Global Admission Control (GAC), and write-ahead log durability -- from Elhemali et al., [Amazon DynamoDB: A Scalable, Predictably Performant, and Fully Managed NoSQL Database Service (USENIX ATC 2022)](https://www.usenix.org/conference/atc22/presentation/elhemali) ([PDF](https://www.usenix.org/system/files/atc22-elhemali.pdf)) and [Amazon Science -- Lessons learned from 10 years of DynamoDB](https://www.amazon.science/blog/lessons-learned-from-10-years-of-dynamodb).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Multi-Paxos Replication Groups & Request Routers

- **Distinct From Original Dynamo (SOSP 2007)**: Unlike the earlier leaderless Dynamo store that relied on version reconciliation, DynamoDB is a multi-tenant managed service using **leader-based Multi-Paxos** replication groups spanning multiple Availability Zones.
- **Partitioning & Request Routing**: A partition key is hashed internally (combined with the sort key when present) to locate the physical partition owning that contiguous, disjoint key-space slice. **Request routers** authenticate/authorize calls, resolve the target partition's replication group, and forward data operations to **storage nodes** (each hosting replicas from many partitions and tenants).
- **Metadata Caching**: Early request routers cached full table-to-partition mappings (achieving ~99.75% cache hit ratio), though cold caches required fetching partition metadata before routing.

### 2.2 Global Admission Control (GAC) & WAL Durability

- **Token-Bucket Admission Control**: Because partitions do not consume provisioned throughput uniformly at the same instant, DynamoDB evolved beyond rigid per-partition limits to **Global Admission Control (GAC)**. Each request router maintains a local token bucket replenished by communicating with GAC every few seconds, backed by partition-level token buckets as a second layer of defense against hot-key overload.
- **Write-Ahead Logs & Scale Proof**: Storage nodes record writes to **write-ahead logs (WAL)** prior to acknowledging durability so crashes reconstruct committed writes. At peak scale during the 66-hour 2021 Amazon Prime Day event, DynamoDB served trillions of API calls peaking at **89.2 million requests per second** with single-digit millisecond latency.

## 3. Architecture & Operational Guardrails

| Hazard                                                 | Root Cause                                                                                   | Guardrail                                                                                                                                       |
| ------------------------------------------------------ | -------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| Hot-partition throttling despite unused table capacity | Skewed key access overwhelming a single physical partition's local token bucket              | Design high-cardinality partition keys and rely on GAC/adaptive capacity only as a burst buffer, not a substitute for balanced key distribution |
| Cold-start routing latency spikes after fleet scaling  | Empty request-router metadata caches triggering synchronized metadata fetches                | Warm router caches incrementally and decouple metadata distribution from the main data-plane hot path                                           |
| Conflating DynamoDB consistency with leaderless Dynamo | Assuming DynamoDB uses vector clocks / sloppy quorums rather than Multi-Paxos leader quorums | Model strongly consistent reads against the Multi-Paxos partition leader and treat eventual reads as follower-served                            |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Amazon DynamoDB: A Scalable, Predictably Performant, and Fully Managed NoSQL Database Service -- USENIX ATC 2022](https://www.usenix.org/conference/atc22/presentation/elhemali)
- [USENIX ATC 2022 Paper PDF (`atc22-elhemali.pdf`)](https://www.usenix.org/system/files/atc22-elhemali.pdf)
- [Lessons learned from 10 years of DynamoDB -- Amazon Science](https://www.amazon.science/blog/lessons-learned-from-10-years-of-dynamodb)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Hot-partition throttling despite unused table capacity | Skewed key access overwhelming a single physical partition's local token bucket | Design high-cardinality partition keys and rely on GAC/adaptive capacity only as a burst buffer, not a substitute for balanced key distribution |
  | Cold-start routing latency spikes after fleet scaling | Empty request-router metadata caches triggering synchronized metadata fetches | Warm router caches incrementally and decouple metadata distribution from the main data-plane hot path |
  | Conflating DynamoDB consistency with leaderless Dynamo | Assuming DynamoDB uses vector clocks / sloppy quorums rather than Multi-Paxos leader quorums | Model strongly consistent reads against the Multi-Paxos partition leader and treat eventual reads as follower-served |
