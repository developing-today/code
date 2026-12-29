# Ladin, Liskov, Shrira, and Ghemawat (1992) -- Providing High Availability Using Lazy Replication

- **Batch**: `21513-b533` (`offset-producer-seat`, Track A, cells `A709-A711`)
- **References**: `Refs #21513`, `Refs #18437`, `Refs #20785`
- **Primary Source**: Rivka Ladin, Barbara Liskov, Liuba Shrira, and Sanjay Ghemawat, "Providing High Availability Using Lazy Replication", _ACM Transactions on Computer Systems (TOCS)_, Vol. 10, No. 4, November 1992, pp. 360-391 (`https://dl.acm.org/doi/10.1145/138873.138877`)

## 1. Core Thesis and Architecture

Ladin, Liskov, Shrira, and Ghemawat (1992) introduced **Lazy Replication**, a foundational replicated-service architecture that decouples client-facing latency and availability from cross-replica consensus. Rather than running a synchronous total-order broadcast protocol (such as Paxos or Viewstamped Replication) on every write, Lazy Replication lets clients specify the **exact ordering constraint** each operation actually needs, while replicas propagate updates asynchronously in the background via **gossip messages**.

The architecture separates concerns between:

- **Front Ends (Clients)**: Maintain a local vector timestamp (`prev`) tracking the causal history of operations observed by that client, and submit queries or updates to any reachable replica.
- **Replica Managers**: Maintain a local value (`val`), a multipart timestamp reflecting applied updates (`val_ts`), a replica timestamp (`rep_ts`), an update log (`log`), and a timestamp table (`ts_table`) summarizing what other replicas have received.

## 2. Three Client-Selectable Ordering Tiers

Lazy Replication exploits application semantics by offering three operation classes with escalating coordination cost:

| Operation Class | Ordering Guarantee                                                                                                                                                     | Execution Cost                                                                                                                                                        |
| --------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| **Causal**      | Ordered after all updates in the client's `prev` vector timestamp; concurrent causal updates may execute in different orders at different replicas unless commutative. | **No synchronous inter-replica coordination**; a single reachable replica accepts and returns immediately once `prev <= rep_ts` (or buffers until gossip catches up). |
| **Forced**      | Globally ordered in the same total order relative to all other **forced** updates across all replicas (while still respecting `prev` causal dependencies).             | Coordinated via a lightweight primary/timestamp-ordering mechanism among replicas without blocking unrelated causal operations.                                       |
| **Immediate**   | Globally ordered relative to **all** operations (both causal and forced) across the system.                                                                            | Highest cost; requires synchronous coordination across replicas before returning (equivalent to linearizable state-machine replication).                              |

## 3. Multipart Timestamps and Gossip Propagation

1. **Multipart (Vector) Timestamps**: Every update receives a unique multipart timestamp `ts` with one component per replica. When replica `i` accepts a causal update, it increments its own entry `rep_ts[i]` and sets `ts = prev` with `ts[i] = rep_ts[i]`.
2. **Causal Readiness (`prev <= val_ts`)**: A replica applies a logged update `u` to its local state `val` only when all causal predecessors (`u.prev`) have already been applied (`u.prev <= val_ts`), guaranteeing causal consistency even when gossip messages arrive out of order.
3. **Duplicate Suppression**: Replicas track executed update IDs (`executed` set) and `ts_table` entries so redundant gossip messages and client retries are strictly idempotent.
4. **Log Garbage Collection**: Using `ts_table` (each replica's view of every other replica's `rep_ts`), a replica safely discards a log record once every replica's known timestamp dominates the record's timestamp.

## 4. Influence on Modern Distributed Systems

- **Causal Consistency & Session Guarantees**: Lazy Replication's front-end `prev` vector directly inspired Bayou's session guarantees (Read Your Writes, Monotonic Reads, Writes Follow Reads, Monotonic Writes) and modern geo-replicated causal stores (COPS, Eiger, GentleRain).
- **Hybrid Consistency Models**: Offering per-operation causal vs. strong/forced ordering prefigured modern systems like RedBlue consistency (Li et al., OSDI 2012) and tunable consistency levels in distributed databases.

## 5. Verification Notes

- Docs-only additive supplement (`compiled_by_producer: false`).
- Integrator verification: check Markdown formatting, verify ACM TOCS DOI (`https://dl.acm.org/doi/10.1145/138873.138877`), and confirm the three ordering tiers (causal, forced, immediate) and multipart timestamp mechanics.
