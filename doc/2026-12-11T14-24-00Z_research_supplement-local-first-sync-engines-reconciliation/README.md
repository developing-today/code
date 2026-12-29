# Research Supplement: Local-First Client Sync Engines and Partial Replication (Track H: H22-H24)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track H (H22 Local-First Software principles, H23 Replicache and Zero optimistic mutation replay, H24 ElectricSQL and PowerSync partial replication)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

This supplement compares client-side sync engine architectures to inform ID's embedded cache, optimistic write path, and partial-replication design:

1. Which architectural traits distinguish local-first applications from thin offline HTTP caches?
2. How do Replicache and Zero reconcile optimistic client edits with authoritative backend state through deterministic replay?
3. How do ElectricSQL and PowerSync partition large datasets into subscribable subsets for browser and mobile clients?

## 2. Primary Source Findings

### 2.1 Local-First Software Principles (H22)

The Ink & Switch paper outlines seven principles for local-first applications: fast local responsiveness, multi-device synchronization, offline availability, collaboration, long-term data longevity, security and privacy by default, and user ownership of local data (see [Local-First Software](https://www.inkandswitch.com/local-first/)).

Key architectural implications:

- **Embedded local store as primary read/write surface**: Interactive reads and writes hit the local database synchronously while background workers replicate deltas asynchronously.
- **Longevity beyond hosted backends**: Local workspaces remain readable and editable even when remote relays are unreachable.

### 2.2 Replicache and Zero Optimistic Replay (H23)

Replicache and Zero provide instant local writes while keeping business invariants authoritative on the server (see [Replicache Documentation](https://doc.replicache.dev/) and [Zero Sync Engine Documentation](https://zero.rocicorp.dev/)).

Core mechanics:

- **Optimistic local execution**: A client applies a named mutator against its local store immediately, updating reactive views in sub-millisecond time while queueing the mutation for upload.
- **Authoritative rebase**: When the backend applies the mutator and streams back the resulting state delta alongside the acknowledged mutation ID, the client rewinds speculative state, applies the authoritative patch, and replays any remaining pending local mutations on top.
- **Incremental view maintenance**: Zero adds incremental relational view updates on client-synced subsets so UI subscriptions refresh with minimal recomputation.

### 2.3 ElectricSQL and PowerSync Partial Replication (H24)

Replicating an entire multi-tenant database to every device is impractical for large workspaces. Two modern sync engines address partial replication with declarative subsets:

- **ElectricSQL Shapes** (see [ElectricSQL Documentation](https://electric-sql.com/docs/intro)): Clients subscribe to HTTP-cacheable Shapes scoped by table, filter predicate, and selected columns. Logical replication deltas stream over offset logs so edge caches can serve shared shapes to many clients.
- **PowerSync Buckets** (see [PowerSync Documentation](https://docs.powersync.com/)): Backend configurations partition tables into parameterized buckets scoped by user or tenant permissions, streaming incremental deltas into a local SQLite database while routing local edits through an outbound upload queue.

## 3. Comparative Summary

| Sync Architecture     | Authority Model                 | Local Query Surface                 | Partial Sync Unit                | Main Trade-Off                                  |
| --------------------- | ------------------------------- | ----------------------------------- | -------------------------------- | ----------------------------------------------- |
| Peer CRDT Local-First | Peer convergence                | Document or graph API               | Document or Merkle subspace      | Complex global invariants and revocation        |
| Replicache / Zero     | Server-authoritative rebase     | Key-value or IVM relational queries | Query-driven synced subsets      | Final confirmation waits for server round-trip  |
| ElectricSQL           | Postgres logical replication    | Local store and reactive hooks      | HTTP-cacheable table Shapes      | Read-path sync focused; writes via app API      |
| PowerSync             | Backend DB + bucket definitions | Embedded SQLite                     | Parameterized permission buckets | Bucket definition updates require client resync |

## 4. Design Takeaways for ID

1. **Serve reads and optimistic edits from the local store**: Keeping interactive paths local preserves responsiveness across high-latency or intermittent links.
2. **Use rebaseable mutators for invariant-heavy domains**: Replicache/Zero-style optimistic replay gives instant UI feedback while letting authoritative hosts validate quotas or schema constraints.
3. **Adopt cacheable shape or bucket descriptors for partial sync**: Declarative, capability-checked read subscriptions let constrained devices sync only active spaces while keeping relay fan-out cacheable.
4. **Decouple inbound delta logs from outbound write queues**: Separating read replication from write upload simplifies retry handling, backpressure, and diagnostics.

## 5. References

1. [Local-First Software](https://www.inkandswitch.com/local-first/)
2. [Replicache Documentation](https://doc.replicache.dev/)
3. [Zero Sync Engine Documentation](https://zero.rocicorp.dev/)
4. [ElectricSQL Documentation](https://electric-sql.com/docs/intro)
5. [PowerSync Documentation](https://docs.powersync.com/)
   | Sync Architecture | Authority Model | Local Query Surface | Partial Sync Unit | Main Trade-Off |
   | --- | --- | --- | --- | --- |
   | Peer CRDT Local-First | Peer convergence | Document or graph API | Document or Merkle subspace | Complex global invariants and revocation |
   | Replicache / Zero | Server-authoritative rebase | Key-value or IVM relational queries | Query-driven synced subsets | Final confirmation waits for server round-trip |
   | ElectricSQL | Postgres logical replication | Local store and reactive hooks | HTTP-cacheable table Shapes | Read-path sync focused; writes via app API |
   | PowerSync | Backend DB + bucket definitions | Embedded SQLite | Parameterized permission buckets | Bucket definition updates require client resync |
