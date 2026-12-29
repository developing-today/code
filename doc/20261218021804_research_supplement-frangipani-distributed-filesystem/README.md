# Research Supplement: Frangipani -- A Scalable Distributed File System (SOSP 1997)

- **Track / Cells**: Track A (`A433`-`A435`)
- **Batch**: `21513-b326`
- **Issue References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Sources**:
  - [Frangipani: A Scalable Distributed File System (Thekkath, Mann, Lee, SOSP 1997)](http://nil.csail.mit.edu/6.824/2021/papers/thekkath-frangipani.pdf)
  - [MIT 6.824 Lecture 11 Notes: Cache Consistency, Frangipani](https://timilearning.com/posts/mit-6.824/lecture-11-cache-consistency-frangipani/)

## 1. Two-Layer Architecture over Petal

Frangipani (DEC Systems Research Center, SOSP 1997) splits a distributed file system into two clean layers:

1. **Petal (Bottom Layer)**: A distributed virtual disk service exposing a large, sparse, replicated block address space that looks like an ordinary local disk to upper layers.
2. **Frangipani (Top Layer)**: Symmetric kernel-level file servers running on top of the shared Petal virtual disk.

Crucially, **Frangipani servers never communicate directly with one another** -- they communicate only with **Petal** and a decoupled **distributed lock service**. Adding, removing, or recovering a file server therefore requires no peer-to-peer membership coordination among file servers.

## 2. Distributed Lock Service and Write-Back Cache Coherence

Each Frangipani server maintains a local **write-back cache** for high performance, kept strongly coherent via **multiple-reader / single-writer locks** backed by renewable leases:

- **Conflict Resolution (Revoke)**: When another server requests a conflicting lock, the lock service sends a `REVOKE` to the current holder:
  - A **read lock** holder must invalidate its cached entries before releasing the lock.
  - A **write lock** holder must flush its metadata log to Petal and flush all dirty data/metadata blocks to Petal **before** releasing the lock.
- **Deadlock Avoidance**: Multi-object operations acquire locks in **two phases** -- first discovering the needed locks, then sorting them globally by inode address and acquiring them in canonical order.
- **Lease Expiration**: Servers continuously renew leases with the lock service; if a server crashes and its lease expires, the lock service triggers recovery before reallocating its locks.

## 3. Per-Server Metadata Logging and Versioned Recovery

- **Private Logs in Petal**: Every Frangipani server owns its own private metadata log and allocation bitmap region inside Petal's sparse address space. **User file data is not logged** (only metadata updates are logged).
- **Crash Recovery**: When a server fails, a recovery daemon acquires an exclusive lock on the crashed server's log and replays only that server's log.
- **Idempotence via Block Version Numbers**: Each metadata block carries a monotonically increasing version number stamped into both the block and its log record. During recovery, a log record is applied **only if** the on-disk block's version number is strictly less than the log record's version -- preventing stale log replay from clobbering newer updates committed by other servers after a prior lock handoff.

## 4. Consistent Snapshots via Barrier Locking

To take a consistent cluster-wide backup, a backup client requests an exclusive global barrier lock. All Frangipani servers enter the barrier, flush their dirty caches to Petal, and pause new modifications; the backup tool then takes an instantaneous **Petal snapshot** and releases the barrier lock.

## 5. Architectural Trade-Offs

1. **Double Logging**: Because both Frangipani (metadata WAL) and Petal (replicated virtual disk) perform logging, writes incur redundant durability overhead.
2. **Trusted Network Assumption**: Frangipani assumes file servers operate inside a trusted administrative domain and relies on kernel-level integration rather than client-side untrusted access control.
3. **Clean Separation of Concerns**: Decoupling block replication (Petal), concurrency/coherence (lock service), and POSIX file semantics (Frangipani) remains a foundational blueprint for modern cloud-native shared-disk filesystems.
