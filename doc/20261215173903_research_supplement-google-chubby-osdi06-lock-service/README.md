# Google Chubby (OSDI 2006): Coarse-Grained Advisory Lock Service and Small-File Metadata

- **Story / Programme**: `developing-today/code#21513` (Refs `#18437`, `#20785`)
- **Batch / Track**: `21513-b216` / Track A (`A286`-`A288`)
- **Primary Reference**: Mike Burrows, _The Chubby lock service for loosely-coupled distributed systems_, USENIX OSDI 2006 (`https://research.google.com/archive/chubby-osdi06.pdf`).

## 1. Design Rationale: Lock Service over Consensus Library

Chubby provides **coarse-grained advisory locking** and **reliable low-volume small-file storage** for loosely-coupled distributed systems (such as GFS and Bigtable primary election and name service metadata). Rather than embedding a Paxos library directly inside every application:

- A Chubby **cell** consists of a small set of replicas (typically 5) electing a **master** via Paxos; writes propagate through Paxos and commit once a majority of replicas acknowledge.
- Serving small files alongside locks allows an elected primary to advertise its address and configuration atomically so thousands of clients can observe it without a separate metadata service.
- Files are read and written **atomically in their entirety** (no partial reads/writes) to discourage storing large payloads.

## 2. Handles, Monotonic Metadata, and Failover Reconstruction

Chubby exposes a strict Unix-like tree of files and directories (e.g., `/ls/foo/wombat/pouch`) supporting advisory reader/writer locks and event notifications:

- **Four Monotonically-Increasing 64-bit Numbers per Node**: Including an **instance number** (strictly greater than any prior node with the same name) and a **content generation number** (files only, incremented on every write), allowing clients to detect mutations unambiguously.
- **Master Failover Handle Reconstruction**: Handles carry a **sequence number** (identifying whether the current or a previous master created the handle) and open-time **mode information**, enabling a newly elected master to reconstruct active client sessions and leases from handles presented by clients.
- **`Poison()`**: Fails outstanding and subsequent operations on a handle without closing it, allowing multi-threaded clients to cancel in-flight calls safely before freeing handle memory.

## 3. Caching, Events, and Coarse-Grained Scope

- **Consistent Client Caching**: Chubby enforces strong cache consistency (invalidating client caches on write) because developers struggle with weak/non-intuitive caching semantics.
- **Event Notifications**: Clients subscribe to file-modification, master-failover (warning that prior events may have been lost and state must be rescanned), and invalid-handle events.
- **Advisory & Coarse-Grained**: Applications needing high-rate fine-grained locks partition lock groups across application-specific lock servers coordinated by Chubby's coarse-grained locks.

## 4. Spec-Gen and Verification Implications

- Coordination-service specs modeled on Chubby should enforce whole-file atomic updates, monotonic instance/generation counters for fencing stale writers, explicit master-failover rescan events, and strict separation between coarse-grained leader-lease coordination and fine-grained data-plane locking.
- **Primary Reference**: Mike Burrows, *The Chubby lock service for loosely-coupled distributed systems*, USENIX OSDI 2006 (`https://research.google.com/archive/chubby-osdi06.pdf`).
