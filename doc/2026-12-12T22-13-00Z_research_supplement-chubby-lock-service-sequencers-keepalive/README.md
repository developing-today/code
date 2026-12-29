# Track A Supplement (A106-A108): The Chubby Lock Service -- Coarse-Grained Advisory Locks, Sequencers & KeepAlive Caching

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems & Consensus) -- `A106`, `A107`, `A108`
- **Created**: 2026-12-12T22:13:00Z

## 1. Scope & Motivation

Mike Burrows's OSDI 2006 paper _The Chubby lock service for loosely-coupled
distributed systems_ established the blueprint for modern coordination services
(such as ZooKeeper and etcd). Rather than forcing every application (GFS,
Bigtable) to embed a Paxos consensus library, Chubby exposes a small-file
hierarchical namespace with **coarse-grained advisory locks**, event
notifications, and strongly consistent client caching.

## 2. Core Design Decisions (`A106`)

| Design Choice                         | Rationale                                                                                                                                                                                   |
| ------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Lock Service vs Consensus Library** | Preserves existing application structure, allows elected leaders to advertise metadata/endpoints in small files, and avoids requiring a quorum of application servers just to make progress |
| **Coarse-Grained Locks (Hours/Days)** | Keeps lock-acquisition RPC rates low and shields clients from stalling during brief lock-server failovers; applications needing fine-grained locks build them locally                       |
| **Advisory (Not Mandatory) Locks**    | Holding a lock on file `F` neither is required to read `F` nor blocks other clients from inspecting `F`, simplifying debugging and administrative tooling                                   |
| **5-Replica Paxos Cell**              | A small cell (typically 5 replicas) elects one master via Paxos; writes replicate to a majority while the master serves reads directly under master leases                                  |

## 3. Sequencers, KeepAlives & Consistent Caching (`A107`)

- **Stale-Lock Fencing via Sequencers**: In asynchronous networks, a delayed
  packet from a former lock holder can arrive after its lock expired and
  another client acquired the lock. A Chubby lock holder can request an opaque
  **sequencer** byte-string encoding the lock name, acquisition mode, and a
  monotonically increasing **lock generation number**, and pass it to
  downstream servers (such as storage servers) to reject stale operations.
- **Write-Through Consistent Client Caching**: Clients cache file contents,
  metadata, and file absence to absorb massive fan-out reads (such as naming
  lookups across ~10,000 machines). Before modifying a file, the master sends
  invalidation requests to caching clients and waits for acknowledgments (or
  session lease expiry), guaranteeing strict cache consistency.
- **KeepAlive Sessions**: Long-lived `KeepAlive` RPCs (accounting for ~93% of
  all RPC traffic in production cells) renew client leases and piggyback cache
  invalidations and file-change notifications.

## 4. Operational Lessons (`A108`)

- **Name Service Dominance**: Although designed for leader election and small
  metadata storage, Chubby's most popular production role became a strongly
  consistent **name service**, driving heavy investment in client caching and
  KeepAlive efficiency to protect master CPU.

## 5. Primary References

- Burrows, M. -- The Chubby lock service for loosely-coupled distributed systems (USENIX OSDI 2006):
  https://research.google.com/archive/chubby-osdi06.pdf
