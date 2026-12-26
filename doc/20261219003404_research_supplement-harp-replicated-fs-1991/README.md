# Research Supplement: Replication in the Harp File System (Liskov et al., SOSP 1991) (A493-A495)

- **Batch**: `21513-b371` (`offset-producer-seat`)
- **Refs**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: B. Liskov, S. Ghemawat, R. Gruber, P. Johnson, L. Shrira, & M. Williams, _Replication in the Harp File System_, Proceedings of the 13th ACM Symposium on Operating Systems Principles (SOSP 1991), pp. 226-238, https://www.cs.cornell.edu/courses/cs614/2003sp/papers/LGG91.pdf

## 1. Core Architectural Idea: Trading Disk Accesses for Network Communication

Harp is a replicated Unix file system accessed via the VFS interface (deployed underneath NFS) that provides high availability and atomic file operations on conventional hardware. Its key performance insight is that **replicating an operation into the volatile memory of backup servers over a LAN is faster than performing synchronous disk writes on a single unreplicated NFS server**:

- **UPS-Backed Volatile Log**: Each replica uses an uninterruptible power supply (UPS) so that in the event of a simultaneous power failure of all replicas, each server can cleanly flush its in-memory log to local disk before shutting down.
- **2b + 1 Group with Witnesses**: To tolerate up to `b` failures, Harp uses `2b + 1` servers consisting of `1` primary, `b` full backups (which maintain a copy of the file system), and `b` lightweight **witnesses**. Witnesses normally do not store the file system; they participate in view changes (derived from Viewstamped Replication) to break ties and form quorums, and temporarily log updates only when a backup is unreachable (promoting to record-holding witnesses until the backup recovers).
- **Performance**: Because synchronous NFS writes commit as soon as the primary receives in-memory ACKs from backups (before disk writes complete), Harp achieved equal or better latency and throughput than unreplicated Unix NFS in SOSP 1991 benchmarks.

## 2. Five-Pointer Log Architecture

Harp extends Viewstamped Replication with an ordered in-memory operation log to support concurrent/overlapped client operations and large on-disk file system state. Five monotonically advancing pointers track each record's lifecycle:

| Pointer                            | Meaning                                                                                | Why the Gap Exists                                                                                                         |
| ---------------------------------- | -------------------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------- |
| `FP` (First/Front Pointer)         | Most recent client modification received by the primary.                               | `FP - CP` gap allows the primary to pipeline/overlap multiple concurrent operations without blocking on prior backup ACKs. |
| `CP` (Commit Point)                | Highest operation committed (acknowledged by backups; latest known commit on backups). | `CP - AP` gap decouples committing to clients from asynchronously applying operations to the local Unix file system.       |
| `AP` (Application Pointer)         | Highest record dispatched to the local file system / disk on this node.                | `AP - LB` gap allows batching and asynchronous disk write scheduling before durability completes.                          |
| `LB` (Local Bottom / Disk Pointer) | Highest record whose effects are confirmed safely on local disk.                       | `LB - GLB` gap prevents discarding log entries while another replica still needs them to catch up.                         |
| `GLB` (Global Bottom)              | Highest record confirmed on disk at _all_ replicas.                                    | Log records at or below `GLB` can be garbage-collected safely.                                                             |

## 3. Failover, Recovery, and Engineering Takeaways

- **View Change & Prefix Recovery**: On primary or backup failure, the surviving quorum (`>= b + 1` nodes, using witnesses as needed) runs a view change that reconstructs the committed prefix from the in-memory logs and elects a new primary; a separated backup replays the log suffix above its `LB` upon rejoin to bring its disk up to date.
- **Lasting Systems Lessons**:
  1. **Witnesses halve storage cost without sacrificing fault tolerance**: separating quorum/tie-breaking votes from full state storage (later echoed in Raft/Paxos witness/arbiter designs) keeps 1-fault-tolerant clusters at 2 data copies + 1 witness instead of 3 full copies.
  2. **Explicit commit vs. apply vs. truncate watermarks (`FP`/`CP`/`AP`/`LB`/`GLB`)** cleanly separate client latency (governed by `CP`) from disk I/O batching (`AP`/`LB`) and log compaction (`GLB`).
  3. **Power-safe RAM (UPS/NVRAM) + network replication** eliminates synchronous local disk fsyncs on the critical write path while preserving durability across both single-node crashes and site-wide power loss.
- **Primary Source**: B. Liskov, S. Ghemawat, R. Gruber, P. Johnson, L. Shrira, & M. Williams, _Replication in the Harp File System_, Proceedings of the 13th ACM Symposium on Operating Systems Principles (SOSP 1991), pp. 226-238, https://www.cs.cornell.edu/courses/cs614/2003sp/papers/LGG91.pdf
  | Pointer | Meaning | Why the Gap Exists |
  | --- | --- | --- |
  | `FP` (First/Front Pointer) | Most recent client modification received by the primary. | `FP - CP` gap allows the primary to pipeline/overlap multiple concurrent operations without blocking on prior backup ACKs. |
  | `CP` (Commit Point) | Highest operation committed (acknowledged by backups; latest known commit on backups). | `CP - AP` gap decouples committing to clients from asynchronously applying operations to the local Unix file system. |
  | `AP` (Application Pointer) | Highest record dispatched to the local file system / disk on this node. | `AP - LB` gap allows batching and asynchronous disk write scheduling before durability completes. |
  | `LB` (Local Bottom / Disk Pointer) | Highest record whose effects are confirmed safely on local disk. | `LB - GLB` gap prevents discarding log entries while another replica still needs them to catch up. |
  | `GLB` (Global Bottom) | Highest record confirmed on disk at _all_ replicas. | Log records at or below `GLB` can be garbage-collected safely. |
