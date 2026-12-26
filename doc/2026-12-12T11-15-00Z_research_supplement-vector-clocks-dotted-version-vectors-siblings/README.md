# Track A Supplement (A76-A78): Vector Clocks & Dotted Version Vectors -- Causal Ordering & Sibling Bounds

- **Status**: Additive research supplement (producer-complete, statically audited; awaiting review and merge)
- **Workstream**: `developing-today/code#21513` (parent `#18437`, epic `#20785`)
- **Track / Matrix Cells**: Track A (Distributed Systems, Consensus, Replication & Fault Tolerance) -- `A76`, `A77`, `A78`
- **Created**: 2026-12-12T11:15:00Z

## 1. Scope & Motivation

Leaderless and multi-master replicated stores cannot rely on wall-clock
timestamps (last-write-wins) without risking silent data loss under clock skew.
Vector clocks and version vectors (Mattern / Fidge, 1988) capture exact causal
partial ordering so replicas can tell whether one update supersedes another or
whether two writes occurred concurrently and must be surfaced as siblings.
Dotted Version Vectors (Preguica et al., 2010) refine version vectors for
client-server stores to prevent sibling explosion while bounding clock size to
server nodes rather than unbounded client IDs.

## 2. Partial Order & Dotted Version Vector Mechanics (`A76`)

| Mechanism                       | Structure & Comparison                                                                                                              | Key Property / Limitation                                                                                                               |
| ------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------- |
| **Vector Clock**                | Map of `(process_id -> counter)`; `A < B` iff `A[i] <= B[i]` for all `i` and strictly less for at least one `j`                     | Captures exact causality without synchronized wall clocks; incomparable vectors (`!(A <= B)` and `!(B <= A)`) prove concurrency         |
| **Version Vector**              | Same partial-order lattice attached to data replicas rather than arbitrary computation events                                       | Grows linearly with every writer ID; using client IDs causes unbounded metadata growth                                                  |
| **Dotted Version Vector (DVV)** | Pairs a downward-closed causal history (version vector) with an isolated update event ("dot", `(server_id, seq)`) per sibling value | Bounds entries to the small set of server replicas and tags each value with the exact update that created it, preventing false siblings |
| **Clock Pruning / Truncation**  | Dropping oldest `(actor, counter)` pairs beyond a threshold (as in original Dynamo)                                                 | Breaks exact ancestry checks and can resurrect deleted/superseded values during reconciliation                                          |

Primary references:

- University of Cambridge -- Distributed Systems Lecture Notes (Vector Clocks & Dotted Version Vectors): https://www.cl.cam.ac.uk/teaching/2122/ConcDisSys/dist-sys-notes.pdf
- GSD / Universidade do Minho -- Logical Clocks in Cloud Databases (Dotted Version Vectors): https://gsd.di.uminho.pt/members/tome/papers/logical_clocks.pdf

## 3. Production Pitfalls (`A77`)

- **Sibling Explosion Under Plain Server-Side Version Vectors**: If two clients
  read the same causal context and write concurrently to the same coordinator
  node using plain version vectors, the coordinator cannot distinguish whether
  the second write saw the first, duplicating siblings depending on delivery
  order. Dotted Version Vectors eliminate this ambiguity.
- **Unbounded Actor Growth From Client-Keyed Clocks**: Keying vector entries by
  ephemeral client or device IDs bloats metadata on every key and forces unsafe
  truncation; key by server/replica ID (with DVV dots) or bound membership
  explicitly.
- **Forgetting Application-Level Sibling Resolution**: Detecting concurrent
  writes is only half the problem; clients must pass back the causal context on
  writes and reconcile siblings deterministically (e.g., via CRDT merge or
  domain merge rules).

## 4. Causal Tracking Guidelines for ID (`A78`)

1. **Use Dotted Version Vectors (Not Client-Keyed Vector Clocks) for
   Multi-Leader Replicated Keys**: Keep vector size proportional to server
   replicas, not clients.
2. **Require Clients to Echo Causal Context on Every Update**: Treat writes
   missing a causal context as concurrent with existing state rather than
   silently overwriting.
3. **Avoid Aggressive Clock Truncation**: If actor sets change, retire actors
   via explicit membership/anti-entropy compaction rather than dropping old
   entries arbitrarily.
   | Mechanism | Structure & Comparison | Key Property / Limitation |
   | --- | --- | --- |
   | **Vector Clock** | Map of `(process_id -> counter)`; `A < B` iff `A[i] <= B[i]` for all `i` and strictly less for at least one `j` | Captures exact causality without synchronized wall clocks; incomparable vectors (`!(A <= B)` and `!(B <= A)`) prove concurrency |
   | **Version Vector** | Same partial-order lattice attached to data replicas rather than arbitrary computation events | Grows linearly with every writer ID; using client IDs causes unbounded metadata growth |
   | **Clock Pruning / Truncation** | Dropping oldest `(actor, counter)` pairs beyond a threshold (as in original Dynamo) | Breaks exact ancestry checks and can resurrect deleted/superseded values during reconciliation |
