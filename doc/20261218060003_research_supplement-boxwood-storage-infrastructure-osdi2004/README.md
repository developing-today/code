# Boxwood: Abstractions as the Foundation for Storage Infrastructure (OSDI 2004)

- **Track / Cells**: Track A (`A442`, `A443`, `A444`)
- **Batch**: `21513-b333` (`offset-producer-seat`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: https://www.usenix.org/conference/osdi-04/boxwood-abstractions-foundation-storage-infrastructure
- **Authors**: John MacCormick, Nick Murphy, Marc Najork, Chandramohan A. Thekkath, and Lidong Zhou (Microsoft Research Silicon Valley, OSDI 2004, pp. 105-120)

## 1. Core Architectural Thesis

Boxwood replaces low-level raw block arrays with higher-level distributed data-structure abstractions (notably distributed B-link trees and chunk stores) as the foundational storage layer for cluster file systems and databases. By encapsulating caching, replication, concurrency control, and crash recovery inside reusable abstractions, upper-layer services avoid reimplementing complex distributed state machinery.

## 2. Fault Model and Replication Protocol

- **Fault assumptions**: Machines are fail-stop and networks may partition.
- **Chained-declustered replication**: Data is protected against single-disk media failure using chained-declustered replication across cluster nodes so that permanent loss of any single disk causes neither data loss nor unavailability.
- **Primary-secondary replication with Paxos state**: Each replicated logical device designates a primary and a secondary replica. On initialization, replicas read configuration state from a Paxos-backed coordination service and monitor peers via a failure detector. When both replicas are healthy, writes execute on both while reads can be served by either.

## 3. Distributed B-Link Tree Concurrency

Boxwood extends single-machine B-link tree concurrency to a multi-machine cluster by enforcing two disciplined constraints:

1. Threads executing across different cluster machines coordinate access to shared tree structures through a global lock service.
2. Buffer-cache coherence and write-ahead logging are integrated with lock acquisition and release so concurrent structural splits and lookups remain serializable across nodes.

## 4. Prototype Evaluation and Lessons

- Evaluated on an eight-machine cluster, Boxwood's abstractions operated close to the throughput and latency limits of the underlying processor, disk, and network hardware.
- An NFSv2 file service built directly on Boxwood's B-link tree and chunk-store abstractions demonstrated that high-level storage primitives can drastically simplify file-system construction without sacrificing raw I/O efficiency.
