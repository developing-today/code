# Research Supplement: Chain Replication & CRAQ -- Dirty/Clean Versioned Reads

- **Batch**: `21513-b106` (`offset-producer-seat`)
- **Track / Cells**: Track A (`A139`-`A141`)
- **Refs**: `#21513`, `#18437`, `#20785`
- **Status**: Docs-only research supplement (`compiled_by_producer: false`)

## 1. Purpose and Scope

This supplement synthesizes classical Chain Replication (van Renesse & Schneider, OSDI 2004) and Chain Replication with Apportioned Queries (CRAQ; Terrace & Freedman, USENIX ATC 2009), grounded in [Theory and Applications of State Machine Replication in Distributed Databases (Emerald / Foundations and Trends in Databases)](https://www.emerald.com/ftdbs/article/16/1/1/1359061/Theory-and-applications-of-state-machine) and [Harmonia: Near-Linear Scalability for Replicated Storage (NSF PAR)](https://par.nsf.gov/servlets/purl/10169216).

## 2. Primary Specification & Grounded Mechanics

### 2.1 Classical Chain Replication (`f + 1` Replicas)

- **Topology & Role Separation**: Organizes `f + 1` replicas into a linear chain (tolerating up to `f` crash failures with an external configuration master):
  - **Head**: Accepts all client write/update requests and forwards them sequentially down the chain.
  - **Middle Nodes**: Apply updates in FIFO order and forward to their immediate successor.
  - **Tail**: Commits each update once it reaches the end of the chain, replies to the client, and serves **all linearizable reads**.
- **Bottleneck**: Because every read must hit the single tail node, aggregate read throughput is capped by a single server even in read-heavy workloads.

### 2.2 CRAQ (Chain Replication with Apportioned Queries)

CRAQ removes the tail read bottleneck while preserving linearizability by maintaining monotonically increasing object version lists on every node:

- **Dirty Propagation**: When a non-tail node receives a new object version from its predecessor, it appends the version marked **`dirty`** and forwards it toward the tail.
- **Tail Commit & Reverse Acknowledgment**: Once the tail commits the version, it propagates an object-specific **replication ack** back up the chain toward the head. When an intermediate node receives an ack matching its latest dirty version, it marks the object **`clean`** (discarding older versions); if newer uncommitted writes are still in flight, the object remains `dirty`.
- **Apportioned Read Path**:
  - **Clean object on any node**: Served immediately with zero extra network hops (linearizable across all `f + 1` replicas).
  - **Dirty object on a non-tail node**: The node queries the tail for the **latest committed version number** (a lightweight metadata round-trip) and returns that committed version locally.

### 2.3 Trade-Offs Under Contention

As documented in the Harmonia analysis, CRAQ delivers near-linear read scaling on read-mostly / uncontended keys at the cost of **reduced write throughput** (due to the extra reverse acknowledgment phase and per-object dirty-set tracking) and extra tail version-query latency on hot, write-contended keys.

## 3. Architecture & Operational Guardrails

| Hazard                                          | Root Cause                                                                     | Guardrail                                                                                                                  |
| ----------------------------------------------- | ------------------------------------------------------------------------------ | -------------------------------------------------------------------------------------------------------------------------- |
| Tail node saturates under read-heavy traffic    | Classical Chain Replication routes 100% of linearizable reads to the tail      | Adopt CRAQ dirty/clean versioning so uncontended reads scale across all `f + 1` chain members                              |
| Stale read on in-flight write in CRAQ           | Serving a `dirty` object locally without checking the tail's committed version | Require non-tail nodes to query the tail's latest committed version whenever an object has an unacknowledged `dirty` entry |
| Lost reverse-ack leaves key permanently `dirty` | Dropped write-completion/ack message never clears the dirty flag               | Reconcile dirty entries on subsequent committed acks or periodic tail-version checkpoints                                  |

## 4. Verification Guidance (For Integrator / Landing Side)

- Confirm this document exists at the declared path, is strict ASCII, and all external URLs resolve cleanly.
- Confirm zero code changes are introduced by this docs-only research supplement.

## 5. Sources

- [Theory and Applications of State Machine Replication in Distributed Databases -- Emerald](https://www.emerald.com/ftdbs/article/16/1/1/1359061/Theory-and-applications-of-state-machine)
- [Harmonia: Near-Linear Scalability for Replicated Storage with In-Network Conflict Detection -- NSF PAR](https://par.nsf.gov/servlets/purl/10169216)
  | Hazard | Root Cause | Guardrail |
  | --- | --- | --- |
  | Tail node saturates under read-heavy traffic | Classical Chain Replication routes 100% of linearizable reads to the tail | Adopt CRAQ dirty/clean versioning so uncontended reads scale across all `f + 1` chain members |
  | Stale read on in-flight write in CRAQ | Serving a `dirty` object locally without checking the tail's committed version | Require non-tail nodes to query the tail's latest committed version whenever an object has an unacknowledged `dirty` entry |
  | Lost reverse-ack leaves key permanently `dirty` | Dropped write-completion/ack message never clears the dirty flag | Reconcile dirty entries on subsequent committed acks or periodic tail-version checkpoints |
