# Authorization CDC Watch Streams & Edge SQLite/D1 Permission Projections

- **Slug**: `authz-cdc-watch-streams-edge-projection`
- **Category**: `topics-concepts`
- **Lane**: `lane-4` (`databases-authz-infra`)
- **Status**: `r2` (Deep Research Article)
- **Last Researched**: `2026-12-27`
- **Next Refresh**: `2027-02-27`
- **Tracking Refs**: `#20785`
- **Related Items**:
  - [SpiceDB Materialize & Zanzibar Leopard Precomputed AuthZ](../software-tools/spicedb-materialize-leopard-precomputed-authz.md)
  - [Offline Sync & Revalidation](../crosscutting/offline-sync-revalidation.md)
  - [Security, Fail-Closed Isolation & Jurisdictions](../crosscutting/security-fail-closed-jurisdictions.md)

## Overview & Motivation

In Zanzibar-style ReBAC systems like **SpiceDB**, answering point checks (`CheckPermission`) is fast, but executing **filtered list queries** (*"return the 50 most recent documents this user can view, sorted by `updated_at`"*) at the edge creates an N+1 or cross-region fanout bottleneck. Projecting authorization state from SpiceDB's open-source **`Watch` API**—or AuthZed Materialize's precomputed **`WatchPermissionSets`** stream—into edge-local **SQLite / Turso (libSQL) / Cloudflare D1** tables turns permission-filtered listing into a single local SQL `JOIN` ([AuthZed SpiceDB Watch API](https://authzed.com/docs/spicedb/concepts/watch); [AuthZed Materialize Snapshots](https://authzed.com/docs/materialize/concepts/snapshots)).

## Protocol Mechanics: Raw `Watch` vs. Materialize `WatchPermissionSets`

| Capability | Open-Source SpiceDB `Watch` API | AuthZed Materialize (`WatchPermissionSets`) |
| :--- | :--- | :--- |
| **Availability** | Open Source, Cloud, Dedicated, Enterprise | AuthZed Dedicated / Enterprise (early access) |
| **Stream Payload** | Raw relationship tuple mutations (`WriteRelationships`, `DeleteRelationships`, `ImportBulkRelationships`) + optional `TransactionMetadata` | Precomputed expanded permission sets & deltas from a point-in-time snapshot |
| **Graph Evaluation** | Consumer must expand indirect groups/hierarchy or restrict projection to direct/bounded relations | Materialize pre-expands schema graph into flat permission sets |
| **Checkpointing** | `WATCH_KIND_INCLUDE_CHECKPOINTS` emits revision checkpoints even on no-op writes | Revision checkpoints + explicit Breaking Schema Change & Snapshot Rotation events |
| **Snapshot Rotation** | Standard SpiceDB GC window (`ZedToken` expiry triggers full re-sync) | Retired snapshot returns `Aborted: Requested Revision Is No Longer Available` -> full backfill |

### Watermarks, Consistency Modes & Fail-Closed Staleness

Every edge replica maintains a single-row `authz_watermark(stream_id PRIMARY KEY, zed_token TEXT, revision_seq INTEGER, updated_at INTEGER)` updated **inside the same SQLite transaction** as the projected tuple inserts/deletes. Matching SpiceDB's consistency model (`minimize_latency`, `fully_consistent`, `<zedtoken>` at-least-as-fresh, `@<zedtoken>` exact snapshot) ([AuthZed Postgres FDW Consistency Control](https://authzed.com/docs/authzed/guides/postgres-fdw)):

- **Read-Your-Writes (`min_zed_token`)**: When a request arrives carrying a `ZedToken` from a recent write, the edge worker compares `req.zed_token` against `authz_watermark.zed_token`.
  - If `local_watermark >= req.zed_token`: execute the local SQLite/D1 `JOIN` immediately.
  - If `local_watermark < req.zed_token` (or watermark age exceeds max staleness budget): **fail closed** by forwarding the query to central SpiceDB (or waiting briefly up to a bounded 50–100 ms barrier before falling back).
- **Schema Change & GC Recovery**: On a breaking schema change or `Aborted: Requested Revision Is No Longer Available`, the projector must pass the new revision token via `optional_starting_after` when re-running the backfill into a shadow table (`authz_tuples_next`), then atomically swap tables (`ALTER TABLE ... RENAME`) so live reads never observe a half-populated projection ([AuthZed Materialize Snapshots](https://authzed.com/docs/materialize/concepts/snapshots)).

## Minimal Rust / TypeScript Projector Architecture (SpiceDB `Watch` -> Turso / libSQL / D1)

1. **Stream Reader (Rust `tonic` gRPC or TypeScript `@authzed/authzed-node`)**:
   - Subscribes to `Watch(WatchRequest { optional_start_cursor: last_zed_token, optional_update_kinds: [WATCH_KIND_INCLUDE_UPDATES, WATCH_KIND_INCLUDE_CHECKPOINTS] })`.
   - Uses `OptionalTransactionMetadata` (`request_id`) for end-to-end replication lag telemetry ([AuthZed SpiceDB Watch API](https://authzed.com/docs/spicedb/concepts/watch)).
2. **Idempotent Batch Applier**:
   - Buffers updates per SpiceDB revision boundary and executes one atomic SQLite transaction:
     - `INSERT OR REPLACE INTO authz_tuples (subject, permission, resource) VALUES (?, ?, ?)` for `TOUCH` operations.
     - `DELETE FROM authz_tuples WHERE subject = ? AND permission = ? AND resource = ?` for `DELETE` operations.
     - `UPDATE authz_watermark SET zed_token = ?, updated_at = ? WHERE stream_id = 'main'`.
   - Because every operation is idempotent and tied to the same transaction as `authz_watermark`, process crashes or gRPC reconnects safely replay from `last_zed_token` with zero duplicate drift.
3. **Edge Distribution**:
   - **Turso / libSQL**: Projector writes to primary libSQL DB; embedded replicas at `Fleet` nodes or Workers sync WAL frames automatically.
   - **Cloudflare D1**: Projector batches revision deltas via D1 HTTP/Worker batch API, accepting higher write-batching latency (hundreds of ms) in exchange for global read replicas.

## SQLite `WITHOUT ROWID` Storage Overhead Analysis (Per 1M Tuples)

A standard SQLite table with a composite text `PRIMARY KEY (subject, permission, resource)` allocates **two separate B-Trees**: a secondary index mapping `(subject, permission, resource) -> rowid` and a main table B-Tree mapping `rowid -> (subject, permission, resource)`, requiring two tree traversals per point lookup and duplicating key bytes ([SQLite Schema Deep Dive — WITHOUT ROWID](https://jyotimoykashyap.medium.com/building-a-key-value-store-from-scratch-part-1-why-sqlite-schema-deep-dive-07496857fd4a)).

Declaring `WITHOUT ROWID` collapses the projection into a **single clustered covering B-Tree**:

```sql
CREATE TABLE authz_tuples (
  subject    TEXT NOT NULL,
  permission TEXT NOT NULL,
  resource   TEXT NOT NULL,
  PRIMARY KEY (subject, permission, resource)
) WITHOUT ROWID;
```

### Quantitative Footprint Estimate (1,000,000 Tuples, 4 KiB Pages)

- **Average Key Payload**: Short canonical IDs (e.g., `user:01j...` 24 B + `view` 6 B + `doc:01j...` 24 B = **~54 bytes**; longer tenant-prefixed URIs ~80 bytes) plus ~10–15 bytes of SQLite record header & cell pointer = **~65–95 bytes/row** raw.
- **Single-Index `WITHOUT ROWID` Footprint**: Accounting for ~65%–75% steady-state B-Tree page fill factor and ~3–4% interior-page overhead, **1M tuples consume ~90–145 MB** on disk (roughly 40%–50% smaller than a default `ROWID` table with a composite primary key).
- **Secondary Index Multiplier Warning**: As Android's SQLite performance documentation emphasizes, every secondary index on a `WITHOUT ROWID` table stores a **full copy of the primary key** ([Android SQLite Performance Best Practices, Dec 2026](https://developer.android.com/topic/performance/sqlite-performance-best-practices)). Adding a reverse lookup index `(resource, permission, subject)` roughly **doubles** storage to ~180–290 MB and doubles write amplification.
- **Overflow-Page Trap**: Richard Hipp notes that `WITHOUT ROWID` tables enforce an index-page maximum inline payload of `~1/4` of a page (`((U-12)*32/255)-23`, ~1 KB on 4 KiB pages) to preserve minimum fanout of 4; storing large blobs in `WITHOUT ROWID` tables can inflate DB size by **3x–4x** due to overflow pages ([SQLite Forum — WITHOUT ROWID Overflow Threshold](https://sqlite.org/forum/forumthread/affcc3182529c594)). Keep `authz_tuples` strictly to short canonical string keys with zero metadata blobs.

## Failure Modes & Cross-Platform / Wasm / Android Implications

1. **Silent Staleness on Revocation**: If the Watch projector stalls while edge reads continue with `minimize_latency`, revoked users can list resources until the staleness ceiling trips. Enforce a hard **heartbeat checkpoint TTL** (e.g., fail closed if no checkpoint arrives for 30s).
2. **Permission Explosion in Deep Hierarchies**: Naive flattening of deep transitive groups into `(subject, permission, resource)` can blow up row counts by 100x on a single org-wide role edit. Project only bounded, list-critical relations (or pair with Leopard/Materialize group-indirection tables) rather than blindly materializing every transitive edge.
3. **Android & Browser Wasm Local Replicas**: On Android (`SQLiteOpenHelper` with WAL mode) and browser Wasm (`wa-sqlite` / OPFS), a per-user scoped projection (only tuples where `subject = current_user`, typically 1k–50k rows = <10 MB) enables offline-first filtered views while central SpiceDB remains the authoritative fail-closed verifier on sync/mutation.

## Evidence Boundaries: Verified Facts vs. Vendor Claims vs. Speculation

- **Verified Facts**:
  - SpiceDB's `Watch` API (available in Open Source) streams relationship mutations, supports `WATCH_KIND_INCLUDE_CHECKPOINTS`, and surfaces `OptionalTransactionMetadata` ([AuthZed SpiceDB Watch API](https://authzed.com/docs/spicedb/concepts/watch)).
  - AuthZed Materialize `WatchPermissionSets` streams deltas over point-in-time snapshots, emits revision checkpoints, invalidates snapshots on breaking schema changes, and returns `Aborted: Requested Revision Is No Longer Available` on snapshot rotation ([AuthZed Materialize Snapshots](https://authzed.com/docs/materialize/concepts/snapshots)).
  - SQLite `WITHOUT ROWID` tables are implemented as single covering B-Trees with a `~1/4`-page overflow threshold (`((U-12)*32/255)-23`), and secondary indexes duplicate the full primary key ([SQLite Forum — WITHOUT ROWID Overflow](https://sqlite.org/forum/forumthread/affcc3182529c594); [Android SQLite Best Practices](https://developer.android.com/topic/performance/sqlite-performance-best-practices)).
- **Derived Engineering Estimates**:
  - The ~90–145 MB per 1M tuples figure is an analytical estimate for 54–80 byte canonical keys at 65%–75% B-Tree fill factor on 4 KiB pages; real-world size depends on key entropy, page size, and `VACUUM` cadence.
- **Speculation & Open Benchmarks**:
  - End-to-end p99 replication lag from a self-hosted SpiceDB `Watch` stream through a Rust projector into Cloudflare D1 vs. Turso embedded replicas under bursty `ImportBulkRelationships` loads has not yet been benchmarked in-repo.

## Relevance to `id`, `Roc`, `Launchpad`, `Super` & `Fleet`

- **`id` (Local-First Documents & Spaces)**: Use a **per-user scoped `WITHOUT ROWID` SQLite projection** for instant offline document/space listing, carrying `ZedToken` watermarks on sync requests so mutations and revocations fail closed at the central SpiceDB/Turso boundary.
- **`Fleet` & `Super`**: Deploy a lightweight Rust `tonic` SpiceDB `Watch` projector writing to Turso/libSQL embedded replicas on `Fleet` edge nodes so multi-tenant dashboards execute filtered `JOIN`s locally with sub-millisecond latency.
- **`Launchpad` & `Roc`**: Apply the same watermark-gated D1/SQLite projection pattern for project/deployment ACL listing in `Launchpad` and private/shared arcade room access in `Roc`.

## Primary Citations

1. [AuthZed Docs — SpiceDB `Watch` API & Checkpoints](https://authzed.com/docs/spicedb/concepts/watch)
2. [AuthZed Docs — Materialize Snapshots, `WatchPermissionSets` & Backfill](https://authzed.com/docs/materialize/concepts/snapshots)
3. [AuthZed Docs — Consistency Control (`minimize_latency`, `fully_consistent`, `ZedToken`)](https://authzed.com/docs/authzed/guides/postgres-fdw)
4. [SQLite Forum — Richard Hipp on `WITHOUT ROWID` Storage Format & Overflow Threshold](https://sqlite.org/forum/forumthread/affcc3182529c594)
5. [Android Developers — Best Practices for SQLite Performance (`WITHOUT ROWID` & Secondary Indexes, Dec 2026)](https://developer.android.com/topic/performance/sqlite-performance-best-practices)
6. [Building a Key-Value Store from Scratch — Why SQLite `WITHOUT ROWID` Cuts Lookups in Half (Nov 2026)](https://jyotimoykashyap.medium.com/building-a-key-value-store-from-scratch-part-1-why-sqlite-schema-deep-dive-07496857fd4a)
