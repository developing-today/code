# Event-Sourced Local-First SQLite (LiveStore Pattern) vs. CRDTs (`Automerge` / `Loro` / `Jazz`)

- **Status**: `r1` (Starter Draft — Queued for `r2` Deep Dive)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-23`
- **Next Refresh**: `2027-02-01`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [LiveStore (`livestorejs/livestore`): Event-Sourced Reactive SQLite & Cloudflare DO Sync](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md)

## Scope & Research Questions

1. Compare Git-like central-authority event sourcing (LiveStore's dual-SQLite + Durable Object SQLite model) against true decentralized CRDTs (`Automerge`, `Loro`, `Jazz CoValues`) for conflict resolution, offline duration, E2EE feasibility, and SQL queryability.
2. Design a permissive Apache-2.0/MIT Rust + Cloudflare Durable Object SQLite event-log pattern for `Super`/`Launchpad` that avoids LiveStore `0.4.0+`'s source-available licensing shift (`#1511`).
3. Analyze event-log compaction/snapshotting strategies so long-lived client SQLite databases do not grow unboundedly.

## Initial Takeaways & Gaps

- **Takeaway**: Event-sourced SQLite shines for structured relational apps with a natural per-workspace authority (e.g., a Cloudflare Durable Object), whereas CRDTs remain essential for collaborative rich text and serverless P2P sync.
- **Gap**: Needs `r2` snapshot/compaction design and E2EE event-encryption feasibility analysis.
