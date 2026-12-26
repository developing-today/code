# Research Supplement: Event Sourcing, CQRS Projections, and Snapshot Compaction (Track H: H28-H30)

Date: 2026-12-11
Parent tracking: developing-today/code#21513 (Refs #18437, #20785)
Track coverage: Track H (H28 Event Sourcing and CQRS read/write separation, H29 projection checkpointing and event upcasting in Marten and EventStoreDB, H30 deterministic snapshot compaction and blue-green projection rebuilds)
Status: Additive research supplement (original 2026-12-02 research track records remain untouched)

## 1. Scope and Questions

ID's append-only journal and folded directory/view indexes share the exact operational surface of Event Sourcing and CQRS systems. This supplement reviews established production patterns for keeping projections fast, evolvable, and crash-safe:

1. How does CQRS separate append-only write validation from materialized read models without coupling query schemas to journal payloads?
2. How do EventStoreDB and Marten manage projection checkpoints, idempotent replay, and schema evolution (upcasting)?
3. How do versioned snapshots bound startup replay time without turning snapshots into an unverified source of truth?

## 2. Primary Source Findings

### 2.1 Event Sourcing and CQRS Separation (H28)

Event Sourcing records every state transition as an immutable, append-only fact rather than overwriting rows in place, while CQRS (Command Query Responsibility Segregation) decouples the write-side command log from one or more optimized read-side projections (see [Martin Fowler: Event Sourcing](https://martinfowler.com/eaaDev/EventSourcing.html), [Martin Fowler: CQRS](https://martinfowler.com/bliki/CQRS.html), and [Azure Architecture: Event Sourcing Pattern](https://learn.microsoft.com/en-us/azure/architecture/patterns/event-sourcing)).

- **Multiple specialized views**: The same append-only journal can feed a relational directory table, a full-text search index, and a timeline summary simultaneously, each optimized for its own read access pattern.
- **Eventual consistency boundary**: When projections update asynchronously, UI clients either read their own writes via optimistic local folding or wait on a monotonically increasing journal position ("as-of" frontier).

### 2.2 Projection Checkpointing and Upcasting (H29)

Production event stores such as EventStoreDB and Marten treat projections as resumable stream consumers backed by explicit checkpoints (see [EventStoreDB Documentation](https://developers.eventstore.com/) and [Marten Event Store Documentation](https://martendb.io/events/)).

- **Atomic checkpointing**: Storing the last processed stream sequence/offset in the same local transaction as the projection's materialized rows makes crash recovery strictly idempotent (exactly-once fold semantics).
- **Upcasting over history mutation**: Because historical events are immutable, schema evolution is handled by pure _upcaster_ functions that transform older event versions (`v1`) into the current in-memory representation (`v2`) during fold, preserving cryptographic hashes of the original log.

### 2.3 Versioned Snapshots and Blue-Green Rebuilds (H30)

Replaying millions of events from offset zero on cold start is prohibitive. Snapshots cache the folded state at a specific journal offset `(projection_version, last_seq)`:

- **Derived and discardable**: Including `projection_version` in the snapshot key allows a code upgrade to invalidate stale snapshots automatically and rebuild cleanly in a shadow table (blue-green rebuild) before atomically swapping the active read view.

## 3. Comparative Summary

| Pattern                       | Consistency Guarantee          | Schema Evolution Strategy | Failure Recovery            | Role in ID                              |
| ----------------------------- | ------------------------------ | ------------------------- | --------------------------- | --------------------------------------- |
| Inline Synchronous Fold       | Read-your-writes               | Upcasters in fold loop    | Atomic DB tx with journal   | Small local directory / metadata tables |
| Async Checkpointed Projection | Eventual (tracked by frontier) | Versioned shadow rebuild  | Resume from last checkpoint | Full-text search, heavy graph views     |
| Versioned Snapshot Cache      | Exact at `(version, seq)`      | Bump `projection_version` | Drop and replay from log    | Fast workspace cold start               |

## 4. Design Takeaways for ID

1. **Commit projection checkpoints in the same transaction as materialized rows**: Co-locating the fold offset with the derived index guarantees crash-safe, idempotent catch-up.
2. **Treat upcasters as pure functions over immutable journal records**: Never rewrite old signed journal entries on disk; transform them in memory during projection fold.
3. **Key every snapshot by both journal frontier and projection schema version**: Automatic version mismatch detection prevents silent corruption after binary upgrades.

## 5. References

1. [Martin Fowler: Event Sourcing](https://martinfowler.com/eaaDev/EventSourcing.html)
2. [Martin Fowler: CQRS](https://martinfowler.com/bliki/CQRS.html)
3. [Azure Architecture: Event Sourcing Pattern](https://learn.microsoft.com/en-us/azure/architecture/patterns/event-sourcing)
4. [EventStoreDB Documentation](https://developers.eventstore.com/)
5. [Marten Event Store Documentation](https://martendb.io/events/)

- **Upcasting over history mutation**: Because historical events are immutable, schema evolution is handled by pure _upcaster_ functions that transform older event versions (`v1`) into the current in-memory representation (`v2`) during fold, preserving cryptographic hashes of the original log.
  | Pattern | Consistency Guarantee | Schema Evolution Strategy | Failure Recovery | Role in ID |
  | --- | --- | --- | --- | --- |
  | Inline Synchronous Fold | Read-your-writes | Upcasters in fold loop | Atomic DB tx with journal | Small local directory / metadata tables |
  | Async Checkpointed Projection | Eventual (tracked by frontier) | Versioned shadow rebuild | Resume from last checkpoint | Full-text search, heavy graph views |
  | Versioned Snapshot Cache | Exact at `(version, seq)` | Bump `projection_version` | Drop and replay from log | Fast workspace cold start |
