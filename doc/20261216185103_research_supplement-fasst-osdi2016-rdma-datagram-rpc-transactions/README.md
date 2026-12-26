# FaSST (OSDI 2016): Fast, Scalable and Simple Distributed Transactions with Two-Sided RDMA Datagram RPCs

- **Track / Matrix Cells**: Track A (`A349`-`A351`)
- **Epic / Story Refs**: `developing-today/code#20785`, `#18437`, `#21513`
- **Batch**: `21513-b263` (`offset-producer-seat`)
- **Primary Sources**:
  - Anuj Kalia, Michael Kaminsky, David G. Andersen, "FaSST: Fast, Scalable and Simple Distributed Transactions with Two-Sided (RDMA) Datagram RPCs", _12th USENIX Symposium on Operating Systems Design and Implementation (OSDI '16)_, November 2-4, 2016, Savannah, GA, USA, ISBN 978-1-931971-33-1: https://www.usenix.org/conference/osdi16/technical-sessions/presentation/kalia
  - Full OSDI '16 Paper PDF: https://files.usenix.org/s3fs-public/cdn/osdi16-kalia.pdf
  - Reference Implementation: https://github.com/efficient/fasst

## 1. Core Thesis: Challenging One-Sided RDMA Orthodoxy

Prior RDMA-accelerated distributed transaction engines (such as FaRM and DrTM+R) relied heavily on **one-sided RDMA verbs** (`READ`, `WRITE`, `ATOMIC`) to bypass remote CPUs. FaSST (OSDI 2016) demonstrated that this design choice carries steep hidden costs at datacenter scale (hundreds of nodes) and that **two-sided RPCs built over Unreliable Datagram (UD) RDMA verbs** (`SEND`/`RECV`) outperform one-sided designs in throughput, scalability, and software simplicity:

1. **Connected QP Scalability Wall**: One-sided RDMA verbs require **connected transports** (Reliable Connected / `RC`), where each pair of communicating threads requires a dedicated Queue Pair (QP). In an $N$-node cluster with $T$ threads per node, all-to-all RC requires $O(N \cdot T)$ QPs per NIC, overflowing the NIC's small on-chip SRAM QP metadata cache and causing PCIe cache misses on every operation.
2. **Round-Trip Amplification**: One-sided data structures (hash tables, B-trees, lock tables) often require multiple sequential remote `READ`s to traverse pointers or resolve collisions, whereas a single two-sided RPC executes the entire pointer chase locally on the remote CPU in one network round trip.
3. **CPU Efficiency Myth**: When RC QPs must be shared across threads (requiring locking) to stay inside NIC SRAM, one-sided `READ` CPU efficiency drops by up to 5.4x, giving FaSST's two-sided UD RPCs 1.7x-2.15x higher cluster-wide CPU efficiency even though both client and server CPUs participate.

## 2. FaSST UD RPC Transport Architecture

FaSST builds a symmetric, request-response RPC layer over RDMA Unreliable Datagram (UD) QPs:

- **Constant QP Footprint**: A single UD QP can send to and receive from any number of remote QPs across the entire cluster, keeping QP state permanently resident in NIC SRAM regardless of cluster size.
- **Doorbell Batching**: Worker threads run multiple lightweight coroutines (user-space fibers) per core to hide network RTT latency. Outgoing RPC requests and server responses are chained and submitted to the NIC with a single MMIO **Doorbell** write, amortizing PCIe overhead without artificially delaying replies to wait for larger batches.
- **Cheap `RECV` Posting**: Because UD uses two-sided verbs, servers must pre-post `RECV` descriptors before incoming `SEND` packets arrive; FaSST batches `RECV` replenishment and uses small inline payloads (up to 56 bytes for peak small-message throughput, reaching 103-106% of single-node CX3 `READ` throughput and 68-80% on Connect-IB).
- **End-to-End Reliability at the Transaction Layer**: Rather than implementing a full sliding-window reliable transport in software, FaSST leverages the low-loss datacenter InfiniBand/RoCE fabric and treats rare UD packet drops as RPC timeouts handled cleanly by transaction aborts and retries.

## 3. Distributed Transaction Protocol (OCC + 2PC + Primary-Backup Replication)

FaSST provides **serializability and durability** for distributed in-memory transactions using Optimistic Concurrency Control (OCC) combined with Two-Phase Commit (2PC) and in-memory primary-backup replication:

1. **Execution Phase (Read/Write Set Construction)**: The coordinator executes reads via two-sided `GET` RPCs to primary partitions, recording each object's version number in its read set and buffering writes locally.
2. **Locking & Validation Phase**: The coordinator sends `LOCK` RPCs (with write payloads) to primaries of write-set keys and `VALIDATE` RPCs to primaries of read-only keys in parallel. Because RPCs execute on the remote CPU, lock acquisition, version comparison, and local hash-table lookup happen atomically in a single round trip without remote `CAS` retry storms.
3. **Logging & Replication (Durability)**: On successful validation, the coordinator replicates commit logs to backup replicas via two-sided `LOG` RPCs before replying to the client, then issues `COMMIT` (or `ABORT` on conflict/timeout) RPCs to install buffered writes and release locks.

## 4. Empirical Results and Systems Design Takeaways

- **Benchmark Gains**: On TATP, FaSST outperformed published FaRM numbers by nearly **2x** while using close to half the hardware resources. On SmallBank, FaSST outperformed DrTM+R by **1.68x** on comparable hardware without relying on data-locality assumptions.
- **Design Principle**: In modern datacenter networks where NIC SRAM and PCIe transactions -- not raw CPU instructions -- are the primary bottleneck, one-sided RDMA bypasses the wrong resource. Two-sided UD RPCs preserve constant NIC state, collapse multi-hop remote pointer chases into single RTTs, and dramatically simplify concurrency control and failure recovery.
  - Anuj Kalia, Michael Kaminsky, David G. Andersen, "FaSST: Fast, Scalable and Simple Distributed Transactions with Two-Sided (RDMA) Datagram RPCs", _12th USENIX Symposium on Operating Systems Design and Implementation (OSDI '16)_, November 2-4, 2016, Savannah, GA, USA, ISBN 978-1-931971-33-1: https://www.usenix.org/conference/osdi16/technical-sessions/presentation/kalia
