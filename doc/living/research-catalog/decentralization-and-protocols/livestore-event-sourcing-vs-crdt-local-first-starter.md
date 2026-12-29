# Event-Sourced Local-First SQLite (LiveStore Pattern) vs. CRDTs (`Automerge` / `Loro` / `Jazz`)

- **Status**: `deep-research-complete` (`r2`)
- **Lane**: `decentralization-and-protocols` (Lane 2)
- **Last Researched**: `2026-12-28`
- **Next Refresh**: `2027-03-28`
- **Parent Epic**: `Refs #20785`
- **Related**:
  - [LiveStore (`livestorejs/livestore`): Event-Sourced Reactive SQLite & Cloudflare DO Sync](./livestore-event-sourced-sqlite-local-first-cloudflare-2026.md)
  - [Comparing Loro 1.x vs. Automerge 3.5 for `id`](../software-tools/loro-shallow-snapshots-and-movable-trees-vs-automerge-for-id.md)
  - [Turso / libSQL](../software-tools/turso-libsql.md)
  - [CRDTs vs. Operational Transform](../topics-concepts/crdts-vs-operational-transform.md)
  - [Keyhive & Subduction (Causal Group Encryption & Local-First Sync)](../protocols-standards/keyhive-subduction-local-first-e2ee.md)

## 1. Executive Summary & Positioning

Local-first application architectures split cleanly along a single fault line: **central-authority event sourcing with reactive SQLite** (exemplified by **LiveStore**) versus **peer-to-peer / authority-free CRDTs** (**Automerge**, **Loro**, and **Jazz CoValues**).

LiveStore models application state like Redux backed by two local SQLite databases—an append-only **event log database** and a derived **state database** materialized deterministically from events—synchronized via a Git-like push/pull protocol against a central per-workspace authority (most commonly a Cloudflare Durable Object with embedded SQLite via `@livestore/sync-cf`) ([The Gnar Repo Roundup](https://www.thegnar.com/blog/repo-roundup-june-2nd); [LiveStore Releases](https://github.com/livestorejs/livestore/releases)). By contrast, CRDT systems embed conflict resolution directly into mathematical merge lattices so any subset of offline peers can converge without rebasing against a central sequencer.

For `Super` and `Launchpad`, the right design is rarely "all event sourcing" or "all CRDTs": relational workspace state (tasks, schemas, filters, permissions, billing) maps naturally to an **Apache-2.0/MIT Rust + Cloudflare Durable Object SQLite event-log engine**, while collaborative rich text, offline vault trees, and server-blind P2P replication require CRDTs (`Automerge` / `Loro`).

## 2. Historical Evolution & Architectural Lineage

1. **Event Sourcing & Client-Side Materialized Views**: Inspired by Redux (actions -> events, reducers -> deterministic SQLite materializers) and Git's push/pull rebase loop, LiveStore treats local SQLite as an ephemeral projection of a globally ordered event stream. Local optimistic writes append to the local event log and immediately materialize into SQLite; on sync, unconfirmed local events rebase onto newly pulled server-ordered events.
2. **CRDT Convergence (`Automerge`, `Loro`, `Jazz`)**:
   - **Automerge & Loro** compile Rust CRDT cores to native targets and WASM, preserving full causal DAGs (with Loro adding Kleppmann Movable Trees and Shallow Snapshots, and Automerge adding Peritext + `Keyhive`/`Subduction` E2EE).
   - **Jazz (`CoValues`)** pairs CRDT primitives (`RawCoMap`, `RawCoList` with BLAKE3 deterministic IDs `co_z<hash>`) with built-in role-based Groups (`reader`, `writer`, `manager`, `admin`, `writeOnly`) and sealed per-member read keys that rotate on revocation ([Classic Jazz Repo Review](https://www.codeline.co/repo-bookmarks/repo-review/2025/classic-jazz-local-first-crdt-database); [Classic Jazz GitHub](https://github.com/garden-co/classic-jazz)).
3. **Sync Transport & Licensing Dynamics**: LiveStore ships first-party adapters for Cloudflare Durable Objects (`@livestore/sync-cf`, including DO RPC transports), ElectricSQL (`@livestore/sync-electric`), and S2 durable streams (`@livestore/sync-s2`), while client adapters use OPFS on web (falling back to in-memory in Safari/Firefox private browsing) and `expo-sqlite` on iOS/Android. Regarding licensing concerns noted during `0.4.0` evaluation, LiveStore's README specifies Apache-2.0 for core packages and its `0.5.1` changelog notes that DevTools no longer requires a sponsor license (`#1511`) ([LiveStore Changelog](https://docs.livestore.dev/changelog/)). Even so, owning a minimal Rust + Cloudflare DO SQLite event-log crate eliminates upstream JS-framework churn and guarantees clean Apache-2.0/MIT governance for `Super` and `Launchpad`.

## 3. Comparative Matrix: Event-Sourced SQLite vs. CRDT Stacks

| Dimension                      | Event-Sourced SQLite (LiveStore Pattern)                                                    | Automerge 3.5 (`samod` / `Keyhive`)                          | Loro 1.x (`Iroh` / `loro-websocket`)                           | Jazz (`CoValues`)                                                   |
| ------------------------------ | ------------------------------------------------------------------------------------------- | ------------------------------------------------------------ | -------------------------------------------------------------- | ------------------------------------------------------------------- |
| **Ordering Authority**         | Central per-workspace sequencer (e.g., Cloudflare DO SQLite)                                | Authority-free causal DAG                                    | Authority-free causal DAG                                      | Authority-free causal DAG + Group log                               |
| **Conflict Resolution**        | Git-like rebase of pending local events onto canonical head; custom domain reducers         | Built-in RGA/Peritext/LWW-Map CRDT merge                     | Built-in Fugue/Movable-Tree/Map CRDT merge                     | Built-in `RawCoMap`/`RawCoList` CRDT merge                          |
| **SQL Queryability**           | First-class reactive SQLite (joins, indexes, aggregations, FTS)                             | None natively (requires secondary projection into SQLite)    | None natively (requires secondary projection)                  | Typed graph/object traversal (`useCoState`), no arbitrary SQL joins |
| **Offline Duration Tolerance** | Good for hours/days; long offline divergence increases rebase conflict surface              | Arbitrary (weeks/months), linear merge without rebasing      | Arbitrary (weeks/months), bounded by shallow-snapshot frontier | Arbitrary, with group-permission replay                             |
| **Server-Blind E2EE**          | Hard if server validates/materializes events; feasible only as opaque encrypted event blobs | Co-designed (`Keyhive` + `BeeKEM` + `Subduction`, pre-audit) | External (`Iroh` + `p2panda-encryption`/MLS)                   | Built-in sealed read keys + Group key rotation                      |
| **Client Runtime Footprint**   | SQLite WASM (~300–500 KB) + lightweight JS/Rust event materializer                          | ~1.15 MB gzipped WASM (or native Rust)                       | ~1.5 MB gzipped WASM (or native Rust)                          | Pure JS/TS + optional Rust/SQLite storage                           |

## 4. Permissive Rust + Cloudflare Durable Object SQLite Event-Log Pattern

To deliver LiveStore's developer ergonomics for `Super` and `Launchpad` under strict Apache-2.0/MIT licensing and Rust-first portability:

1. **Canonical Workspace Sequencer (Cloudflare DO SQLite)**:
   - Each workspace maps 1:1 to a Cloudflare Durable Object with embedded SQLite (`events(seq INTEGER PRIMARY KEY AUTOINCREMENT, event_id TEXT UNIQUE, actor_id TEXT, schema_ver INT, payload BLOB, created_ms INT)`).
   - Clients push batches `(last_known_seq, pending_events[])` over WebSocket or DO RPC. If `last_known_seq == head_seq`, the DO appends atomically and broadcasts `(seq, event)` to connected sockets; if behind, the DO returns the missing delta `[last_known_seq + 1 .. head_seq]` so the client rebases locally before retrying.
2. **Dual-SQLite Client Engine (Rust / Wasm / Android)**:
   - Maintain a local `event_log.db` (confirmed canonical events + unconfirmed pending queue) and `state.db` (pure deterministic SQLite tables populated by Rust materializer functions).
   - On rebase, roll back `state.db` to the last confirmed checkpoint (or replay from the latest snapshot), apply canonical remote events, then re-apply surviving local pending events with deterministic conflict policies.
3. **Opaque-Payload E2EE Mode**:
   - Because the Durable Object only needs `(seq, event_id, epoch_id, ciphertext)` to sequence and broadcast events, a workspace can encrypt `payload` client-side with a group symmetric key (AEAD ChaCha20-Poly1305) at the cost of losing server-side event validation and server-side materialized read APIs.

## 5. Event-Log Compaction & Snapshotting Strategies

Unbounded append-only event logs eventually bloat client OPFS/Android storage and slow cold-boot replay. Three production compaction patterns mitigate this:

- **Epoch Checkpointing (Periodic State Snapshots)**: Every `N` events (e.g., `N = 5,000` or when log size > 10 MB), serialize a canonical SQLite snapshot (or deterministic table dump + `checkpoint_seq`) to R2/object storage. New devices download the latest snapshot at `checkpoint_seq` and only replay tail events `seq > checkpoint_seq`.
- **Two-Tier Client Retention**: Keep the full event log on the Durable Object / R2 archive for auditability, while clients prune confirmed local events older than `checkpoint_seq - safety_window` once `state.db` is fsynced at `checkpoint_seq`.
- **Tombstone & Schema-Migration Compaction**: When a breaking schema migration runs, emit a `SnapshotBarrier` event that freezes the old materializer version and establishes a clean base state for subsequent events, preventing clients from carrying legacy reducer code forever.

## 6. Failure Modes, Performance Bottlenecks & Trade-Offs

1. **Long-Offline Rebase Storms**: If an offline client accumulates hundreds of domain events that mutate rows deleted or schema-migrated by other peers, naive replay fails or triggers semantic conflicts that require explicit compensating events or UI conflict resolution.
2. **OPFS Private-Browsing Fallback**: On web browsers (notably Safari and Firefox private windows), OPFS is unavailable and LiveStore-style engines must fall back to in-memory SQLite, risking unsynced local state loss on tab reload.
3. **Single-DO Write Ceiling**: A single Cloudflare Durable Object serializes writes cleanly per workspace (hundreds to low thousands of small SQLite transactions/sec), but mega-tenants with massive concurrent bot/agent telemetry must shard event streams by sub-workspace or project ID to avoid DO CPU/SQLite lock contention.
4. **E2EE vs. Server-Side Indexing Tension**: Encrypting event payloads end-to-end prevents the Durable Object from enforcing relational foreign-key invariants or serving webhooks/search indexes directly, pushing validation entirely to clients and requiring client-signed event envelopes to detect Byzantine peers.

## 7. Epistemic Audit: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - LiveStore runs two SQLite databases on the client by default (state database + event log database), syncs via a Git-like push/pull model, supports Cloudflare Durable Objects with DO SQLite via `@livestore/sync-cf`, uses OPFS on web (with in-memory fallback in Safari/Firefox private browsing) and `expo-sqlite` on mobile, and its `0.5.1` changelog notes that DevTools no longer requires a sponsor license (`#1511`) ([The Gnar Roundup](https://www.thegnar.com/blog/repo-roundup-june-2nd); [LiveStore Changelog](https://docs.livestore.dev/changelog/)).
  - Classic Jazz (`garden-co/classic-jazz`, MIT) implements CRDT `CoValues` with BLAKE3 IDs, Groups-as-CoValues with 5 permission roles, and sealed per-member read keys with key rotation on revocation ([Classic Jazz Review](https://www.codeline.co/repo-bookmarks/repo-review/2025/classic-jazz-local-first-crdt-database)).
- **Vendor Claims (Requires Local Benchmarking)**:
  - LiveStore's beta status warning explicitly notes it is not yet ready for all production scenarios; real-world rebase latency and OPFS write amplification on 100K-row SQLite workspaces have not yet been benchmarked in this repository.
- **Speculation & Open Design Items**:
  - Combining a minimal Rust + Cloudflare DO SQLite event log for structured `Super`/`Launchpad` metadata with Loro/Automerge CRDT blobs for rich-text documents appears to minimize both rebase complexity and CRDT query limitations, but requires a prototype benchmark comparing cold-start hydration time against pure SQLite + Turso sync.

## 8. Cross-Platform, Wasm & Android Implications

- **Android & Desktop**: Native Rust SQLite (`rusqlite` / `libsql`) avoids WASM SQLite overhead, integrates cleanly with 16 KB ELF page alignment on Android, and allows background sync workers to pull canonical event deltas without waking a WebView.
- **Browser Wasm**: Running SQLite-WASM in a Dedicated/Shared Worker over OPFS keeps UI frames smooth while serving reactive queries over a typed worker RPC channel.

## 9. Concrete Relevance to `id`, `Roc`, `Launchpad`, `Super`, and `Fleet`

- **`Super` & `Launchpad`**: Workspace dashboards, task boards, deployment pipelines, and structured configuration tables need arbitrary SQL joins, filters, and aggregations—making an Apache-2.0/MIT Rust + Cloudflare DO SQLite event-log engine the cleanest primary state layer.
- **`id`**: Personal/team vaults with rich text, nested movable folders, and multi-week offline P2P sync over `Iroh` should stay on CRDTs (`Loro 1.x` / `Automerge 3.5`), projecting derived metadata into local SQLite solely as a read/search cache.
- **`Fleet`**: Distributed agent runbooks and telemetry ledgers fit the append-only event-log model well when sequenced per cluster/workspace DO, with R2 snapshots keeping worker cold-boot replay under a few milliseconds.
- **`Roc`**: Deterministic event materializers (`Model, Event -> Model`) map directly to pure `Roc` state-transition functions, allowing identical business-logic reducers to run inside browser Wasm, Android native hosts, and Cloudflare edge workers.

## 10. Primary Citations

- [LiveStore Changelog (`0.4.0`–`0.5.1`, `#1511`) — LiveStore Docs](https://docs.livestore.dev/changelog/)
- [LiveStore Releases (`livestorejs/livestore`) — GitHub](https://github.com/livestorejs/livestore/releases)
- [Repo Roundup: LiveStore Architecture & Adapters — The Gnar Company (Jun 2025)](https://www.thegnar.com/blog/repo-roundup-june-2nd)
- [Classic Jazz: Local-First CRDT Database Review — Codeline (Nov 2025)](https://www.codeline.co/repo-bookmarks/repo-review/2025/classic-jazz-local-first-crdt-database)
- [Classic Jazz (`garden-co/classic-jazz`) — GitHub](https://github.com/garden-co/classic-jazz)
