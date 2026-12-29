# Research Supplement: Distributed Locks, Monotonic Fencing Tokens, and Idempotency (Track H: H40-H42)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track H (H40 distributed lock failure modes under process pauses and clock drift without fencing tokens, H41 lease-based coordination and CAS storage validation in etcd, H42 idempotency keys and optimistic concurrency control as lock-free alternatives for ID sync and background jobs)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

Multi-node ID deployments run background compaction, indexers, scheduled producers, and webhook/sync workers where two workers must not corrupt shared state. Teams often reach for a simple TTL-based distributed lock (e.g., Redis `SET NX EX`), only to hit subtle split-brain overwrites under load:

1. Why do TTL-based distributed locks fail to guarantee mutual exclusion during process pauses, network delays, or wall-clock jumps unless paired with monotonic fencing tokens?
2. How do consensus-backed leases and versioned compare-and-swap (CAS) transactions in `etcd` enforce correctness at the storage layer?
3. When do optimistic concurrency control (OCC) and HTTP/RPC idempotency keys eliminate the need for distributed locks altogether?

## 2. Primary Source Findings

### 2.1 Process Pauses, Clock Drift, and Monotonic Fencing Tokens (H40)

Martin Kleppmann's canonical analysis of distributed locking demonstrates two distinct goals: **efficiency** (avoiding duplicate work, where an occasional overlap is harmless) vs. **correctness** (preventing data corruption, where overlap is fatal) (see [Martin Kleppmann: How to Do Distributed Locking](https://martin.kleppmann.com/2016/02/08/how-to-do-distributed-locking.html)).

- **The pause hazard**: Worker A acquires a lease with a 10-second TTL, stalls for 15 seconds (GC pause, kernel page fault, VM live migration, or network congestion), and wakes up believing it still holds the lock -- right after Worker B acquired the expired lease. Both write concurrently to storage.
- **Fencing tokens**: Every lock acquisition must return a strictly monotonically increasing integer token (`fence_token = 33`, then `34`), and the **storage layer itself** must reject any write carrying a token lower than the highest token it has already observed. Without storage-side fencing, no lock service alone can guarantee safety.

### 2.2 Consensus Leases and Storage-Side CAS (H41)

Consensus-backed coordination stores like `etcd` provide Raft-ordered revisions (`mod_revision`, `create_revision`), TTL leases that automatically revoke attached keys on keepalive loss, and atomic `Txn(If(Compare), Then(...), Else(...))` compare-and-swap operations (see [etcd v3.5 API Learning Guide](https://etcd.io/docs/v3.5/learning/api/) and [etcd Repository](https://github.com/etcd-io/etcd)).

- **Single-node SQLite parallel**: Even on a single-host ID node, the exact same fencing principle applies to background jobs -- record `(owner_id, lease_epoch, expires_at)` in SQLite and gate every state transition with `WHERE lease_epoch = ?` so a stalled worker can never clobber a newer runner's writes.

### 2.3 Idempotency Keys and Optimistic Concurrency Control (H42)

For most user-facing API mutations and sync pushes, holding a distributed lock across network round trips is unnecessary and hurts availability:

- **Optimistic Concurrency Control (OCC)**: Carry an entity version/ETag (`If-Match` or expected parent hash) on writes; if another writer won the race, fail fast with `409 Conflict` / `412 Precondition Failed` and let the caller rebase or merge.
- **Idempotency keys**: Clients attach a unique `Idempotency-Key` header on mutating requests; the server records `(key, request_hash, response)` atomically inside the same transaction as the state change so retries after network timeouts return the exact original outcome without duplicating side effects (see [Stripe Engineering: Designing Robust and Predictable APIs with Idempotency](https://stripe.com/blog/idempotency) and [IETF HTTP Idempotency-Key Header Draft](https://datatracker.ietf.org/doc/draft-ietf-httpapi-idempotency-key-header/)).

## 3. Design Implications for ID

| Coordination Need                 | Recommended Pattern for ID                                          | Guardrail                                                        |
| :-------------------------------- | :------------------------------------------------------------------ | :--------------------------------------------------------------- |
| Document / metadata writes        | OCC via content hash / version CAS (`If-Match`) or CRDT merge       | Avoid distributed locks on interactive user write paths          |
| Retriable API / webhook mutations | `Idempotency-Key` stored in the same transaction as the mutation    | Reject key reuse with mismatched payload hash (`422`)            |
| Single-writer background jobs     | Lease with monotonic `epoch` + storage-side `WHERE epoch = ?` check | Never rely on client-side TTL clocks alone for safety            |
| Efficiency-only dedupe            | Best-effort lease / claim doc with automatic expiry                 | Design task body to be idempotent if two workers briefly overlap |

## 4. Open Questions and Follow-Up Hooks

- Should ID's HTTP mutation endpoints adopt the IETF `Idempotency-Key` header convention for document creation and batch import endpoints?
- Where in ID's background compaction/indexing pipeline does an explicit monotonic `lease_epoch` column eliminate race windows during crashes or restarts?

## 5. Primary Sources

1. [Martin Kleppmann: How to Do Distributed Locking](https://martin.kleppmann.com/2016/02/08/how-to-do-distributed-locking.html)
2. [etcd v3.5 API Learning Guide](https://etcd.io/docs/v3.5/learning/api/)
3. [etcd Repository](https://github.com/etcd-io/etcd)
4. [Stripe: Designing Robust and Predictable APIs with Idempotency](https://stripe.com/blog/idempotency)
5. [IETF HTTP Idempotency-Key Header Field Draft](https://datatracker.ietf.org/doc/draft-ietf-httpapi-idempotency-key-header/)
   | Coordination Need | Recommended Pattern for ID | Guardrail |
   | :--- | :--- | :--- |
   | Document / metadata writes | OCC via content hash / version CAS (`If-Match`) or CRDT merge | Avoid distributed locks on interactive user write paths |
   | Retriable API / webhook mutations | `Idempotency-Key` stored in the same transaction as the mutation | Reject key reuse with mismatched payload hash (`422`) |
   | Single-writer background jobs | Lease with monotonic `epoch` + storage-side `WHERE epoch = ?` check | Never rely on client-side TTL clocks alone for safety |
   | Efficiency-only dedupe | Best-effort lease / claim doc with automatic expiry | Design task body to be idempotent if two workers briefly overlap |
