# Research Supplement: The Chubby Lock Service (OSDI 2006)

- **Batch**: `21513-b234` | **Track**: `A` (`A310`-`A312`)
- **Primary Source**: [Mike Burrows, The Chubby Lock Service for Loosely-Coupled Distributed Systems (OSDI 2006)](https://research.google.com/archive/chubby-osdi06.pdf)
- **Refs**: `#21513`, `#18437`, `#20785`

## 1. A310 -- Design Philosophy: Coarse-Grained Lock Service + Small-File Store

Burrows (OSDI 2006) describes Google's Chubby service, designed for **coarse-grained locking** (locks held for hours or days, such as leader election in GFS and Bigtable) and **reliable low-volume metadata storage**, prioritizing high availability and operational simplicity over high throughput.

- **Lock Service over Consensus Library**: Exposing a familiar file-system-like lock service rather than embedding a Paxos consensus library in every application avoids forcing distributed teams to integrate consensus state machines and lets elected primaries advertise their identity/parameters by writing small files that thousands of clients read.
- **Cell & Replica Architecture**: A Chubby cell typically comprises **five replicas** running Paxos to elect a single **master** backed by a master lease (majority promise not to elect a different master for a bounded interval). All client reads and writes flow through the master; replicas maintain the small RAM-and-disk database.
- **Advisory Locks and Monotonic Metadata**: Locks are **advisory** (exclusive writer or shared reader; they only conflict with other lock acquisitions, not file I/O). Each node carries four monotonically increasing 64-bit numbers (`instance number`, `content generation`, `lock generation`, `ACL generation`) plus a 64-bit file-content checksum.

## 2. A311 -- Sequencers, Sessions, Events, and Client Caching

- **Sequencers (Fencing Tokens)**: Because network delays or client pauses can cause a former lock holder to emit stale RPCs after losing its lock, Chubby lets a lock holder request a **sequencer** (an opaque string containing the lock name, acquisition mode, and monotonic lock generation number). Clients pass the sequencer to downstream storage servers (or bind it via `SetSequencer()`), which verify that the sequencer is still current before executing mutating operations.
- **Sessions, `KeepAlive`, and Client Caching**: Clients maintain lease-based sessions with the master via blocking `KeepAlive` RPCs. Clients aggressively cache file data, metadata, negative lookups (file absence), and open handles; before modifying a file, the master sends invalidations piggybacked on `KeepAlive` responses and waits for client acknowledgments (or lease expiry), keeping client caches strictly consistent.
- **Asynchronous Event Up-Calls & `Poison()`**: Clients subscribe to events (file modified, master failed over, handle invalidated, lock acquired, conflicting lock request). Calling `Poison()` fails outstanding and future operations on a handle without closing/freeing it, letting multi-threaded clients cancel calls safely.

## 3. A312 -- Failover Resilience, Scaling, and Spec-Gen Invariants

- **Grace Period / Jeopardy on Master Failover**: When a master fails over, clients enter a grace-period ("jeopardy") window, flushing caches and waiting while a new master reconstructs open handles and locks from persistent state and client reconnects -- allowing coarse-grained locks to survive planned or transient master restarts without dropping sessions.
- **Scaling to Thousands of Clients**: Proxies aggregate `KeepAlive` traffic and read-only cache-backed requests for thousands of observers watching a single primary-advertisement file.
- **Spec-Gen Invariants**: Any distributed leader-election or coordination design modeled on Chubby MUST enforce: (1) fencing via monotonic sequencers/generation numbers on every downstream state mutation (advisory locks alone cannot prevent split-brain writes), (2) strict cache invalidation before write completion, and (3) explicit client handling of master-failover and handle-invalidation events (rescanning state rather than assuming missed events were delivered).
