# LinkedIn Samza (VLDB 2017): Stateful Scalable Stream Processing, Host Affinity, and Lambda-less Reprocessing

- **Batch**: `21513-b320` (`code-producer-seat`)
- **Track / Cells**: Track A (`A424`-`A426`)
- **Primary Source**: https://scispace.com/pdf/stateful-scalable-stream-processing-at-linkedin-3rvj4edrea.pdf (Shadi A. Noghabi et al., Proc. VLDB Endowment Vol. 10, No. 12, August 2017)
- **Tracking**: `Refs #21513`, `Refs #18437`, `Refs #20785`

## 1. Architectural Overview and Partitioning Model

Samza is a distributed stateful stream processing system developed and operated at LinkedIn across multiple datacenters (spanning hundreds of terabytes of state and hundreds of production applications, from 2 input streams up to ~900 input streams with over 27,000 total partitions).

- **Horizontal scaling**: Samza splits input sources (such as Kafka, Databus, or Kinesis) into partitions via consistent hashing and maps each partition to a single identical task, enabling near-linear scaling as containers are added.
- **Co-located local state**: Rather than querying remote databases on every event, Samza stores persistent task state locally alongside the stream processor (improving latency and throughput by more than 100x compared to remote storage). For good-locality workloads, caching allows on-disk local stores to perform close to in-memory stores.

## 2. Fault Tolerance and Host Affinity

Stateful stream processors face high recovery overhead when a container crashes and must rebuild gigabytes to terabytes of local state from a durable changelog stream:

- **Parallel recovery**: Tasks recover independently in parallel, keeping recovery time independent of the total number of affected tasks.
- **Host Affinity**: When a container fails or restarts, Samza requests the cluster scheduler to place the restarted container back on the same physical host where its local on-disk state directory already resides. Instead of replaying the entire state history from scratch, the task catches up only on the delta since the last checkpoint, reducing restart time to an almost constant value regardless of total state size.

## 3. Lambda-less Reprocessing

Production streaming pipelines frequently require reprocessing historical streams or database snapshots after logic updates or bug fixes. Samza supports a **Lambda-less** architecture in which a single system handles both real-time event streams and historical reprocessing, avoiding maintaining separate batch and streaming codebases while minimizing impact on live real-time traffic.

## 4. Operational Trade-offs Noted in the Paper

- **Container sizing**: Determining the optimal number of containers remains challenging under unpredictable workload shifts, motivating adaptive/dynamic container scaling as future work.
- **Access patterns**: On-disk local stores rely on caching to approach in-memory speeds on high-locality workloads, whereas uniformly random access patterns incur higher disk overhead while still maintaining acceptable throughput.

## 5. Verification Checklist (Static Audit)

- Confirm partitioning model (consistent hashing into partitions mapped to identical tasks) and >100x local-state advantage over remote storage.
- Confirm Host Affinity reduces restart recovery time from linear in state size to near-constant by reusing local disk state on the same host.
- Confirm Lambda-less reprocessing supports both real-time and historical reprocessing within one engine.
