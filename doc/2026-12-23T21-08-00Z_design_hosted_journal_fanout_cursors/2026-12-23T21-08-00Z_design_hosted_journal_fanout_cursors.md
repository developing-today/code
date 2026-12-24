# Hosted journal fan-out readers with consumer-group cursors (#22870)

## Request and intent

Drew asked on 2026-12-18 for all effort to go to the id project, including scalability and performance in the cloud. #22870 (IDEA-0496, from Track B of the research fan-out, `pkgs/id/book/research/research-data.md`) asks for a design of hosted fan-out readers over the journal with consumer-group-style cursors, and for an evaluation of Redpanda- and NATS-class brokers strictly as projection transport, never as a second source of truth.

This record specifies the reader model for the hosted worker (`pkgs/id/hosted-worker`) and says where a broker could sit. It changes no code. The slices at the end are the implementation plan.

## What exists today

Read at `main` on 2026-12-23.

- **The journal of record** is the bridge event log: `bridge_events (author, seq, id, bytes, …)` in each tenant's `UserDO` SQLite (`src/bridge-store.ts`), or in the tenant's D1 database once the tenant is rehomed (`src/d1-bridge-store.ts`, #15538). Its key is `(author, seq)`. It has no tenant-wide order: nothing records which event committed first across authors.
- **Peer sync** reads it by per-author watermarks. `SyncCoord` (`src/sync-coord.ts`) keeps one live session per `(tenant, peer)` and stores the last agreed `[{author, next_seq, head}]` vector. The range-reconciliation party (`bridge-session.ts`) loads `syncEntries()`, which returns the whole sync set every session.
- **Admission** runs prepare hooks and outbox hooks around each append (`src/bridge-admission.ts`). Outbox delivery is in-process and at-least-once, keyed by operation id, and retried by the admission journal. Hooks are code compiled into the worker, not external consumers.
- **One cursor-based reader already exists, for a different log.** `ReferenceStore` (`src/references.ts`) emits `reference_outbox (seq INTEGER PRIMARY KEY AUTOINCREMENT, …)` and serves `outboxAfter(afterSeq, limit)`. `ReferenceIndex` (`src/reference-index.ts`) folds it with a per-source reconciliation cursor, ignores replays whose seq is not newer, and can be rebuilt from the outbox. This is the pattern to generalize.
- **No queue or broker binding** exists in `wrangler.deploy.toml`. Cross-tenant work (the public-plane GC, the holder backfill of #29536) is driven by the cron, walking `TENANCY_DB` bindings in order with a cursor kept in `meta`.

## Readers that need this

Each of these would otherwise re-read whole chains or ride a hook inside the write path:

1. Search and listing projections over a tenant's own events (the native side's Atlas sweeps already think in cursors).
2. Notification and webhook delivery to a user's other devices or apps.
3. Cross-tenant operator projections: usage meters (#23109's `meter_rollup`), abuse and quota signals, the publication index.
4. Mirrors to another host: the basement-cluster pack (#10697) and the self-hosted tier (#22279) want a tail of a tenant's journal without a full peer session.

A hook is the wrong home for these. It runs inside admission, so a slow or failing reader delays or blocks writes, and a reader added later has no way to start from the beginning.

## Constraints

- **The journal stays the only truth.** A reader's state, and anything a transport holds, must be rebuildable by reading the journal from offset zero. Losing a broker or a queue loses only latency.
- **No change to the event or its signature.** Offsets are local commit metadata, never part of signed bytes or peer sync.
- **Writes stay cheap.** Appending an event may add one row in the same SQLite transaction, nothing more. No consumer work runs on the write path.
- **Tenant isolation and #3401 partitioning.** A per-tenant reader sees one tenant's log. A cross-tenant reader is an operator role that walks tenants through the registry, as the holder backfill does, and never gets a merged multi-tenant log.
- **Residency moves.** A tenant can move from the Durable Object to D1. Offsets must mean the same thing on both sides, or every consumer would restart.
- **Retention.** The log is never trimmed today (#5869 §2.2 floor). The design must still say what a cursor below a future trim point means.

## Design

### 1. A tenant-wide commit offset

Each tenant's log gains a dense commit order:

```sql
CREATE TABLE IF NOT EXISTS bridge_log_offsets (
  offset  INTEGER PRIMARY KEY,   -- 1, 2, 3 … with no gaps, per tenant
  author  TEXT NOT NULL,
  seq     INTEGER NOT NULL,
  kind    TEXT NOT NULL CHECK (kind IN ('event', 'fork')),
  UNIQUE (author, seq, kind)
);
```

The row is written in the same transaction as the `bridge_events` insert (or the fork record), with `offset = max + 1`. A waiting event gets its offset when it is released into the chain, not when it arrives, so offset order is always a valid causal order of applied events. A fork gets its own row of kind `fork`, so a reader learns about a fork at the point the store did.

The offset is per tenant (per log), like a single-partition Kafka topic. One tenant's write rate is bounded by one Durable Object or one D1 database anyway, so more partitions inside a tenant would add ordering cost and buy no throughput.

**Backfill.** Existing tenants get offsets assigned once, in `(author, seq)` order, when the table is created. That order is causal per author and arbitrary across authors, which is what any reader of today's log already sees.

**Rehome.** `d1-rehome.ts` copies `bridge_log_offsets` with the events and verifies it as part of `canonical()`. The D1 side continues from the copied maximum. A consumer's cursor therefore keeps working across the move.

### 2. Consumer groups

A consumer group is a named reader of one tenant's log:

```sql
CREATE TABLE IF NOT EXISTS bridge_consumer_groups (
  group_id      TEXT PRIMARY KEY,     -- e.g. "search", "notify:device-3"
  committed     INTEGER NOT NULL,     -- every offset <= committed is done
  lease_holder  TEXT,                 -- the member processing the next batch
  lease_until   INTEGER,              -- ms; an expired lease is free
  lease_from    INTEGER,
  lease_to      INTEGER,
  created_ms    INTEGER NOT NULL,
  updated_ms    INTEGER NOT NULL
);
```

The table lives beside the log (UserDO SQLite, or tenant D1), so the cursor commits with the tenant's own data and moves with it.

Operations, all internal routes on the owning `UserDO` (or the tenant Worker script, which already fronts D1-resident tenants):

- `poll(group, member, max)`: if no live lease is held by someone else, take a lease on `(committed, committed + n]` for up to `max` entries and return them with their offsets. Each entry carries the event bytes, or the fork pair, read through the store's existing readers.
- `commit(group, member, to)`: requires the member's live lease and `lease_from < to <= lease_to`, then advances `committed` and releases the lease. Commits never go backwards.
- `seek(group, offset)`: operator-only. Moves `committed` to rebuild a projection or to skip.
- `lag(group)`: `max(offset) - committed`, the one number an operator alarms on.

One lease per group means one active member per tenant per group. That is the right default: per-tenant volume is small, ordered processing is simpler, and the scale-out unit is the tenant, not the member. Many members of one group still spread across tenants, because each tenant's lease is independent.

Delivery is at-least-once. A member that crashes after processing and before `commit` sees the batch again after its lease expires. Projections must apply idempotently by offset, as `ReferenceIndex` already does by seq.

### 3. Waking readers

Polling every tenant on a timer does not scale to many idle tenants. Two signals, neither authoritative:

- **Pull, the default.** A cross-tenant group's driver walks the registry like the holder backfill does, but asks each tenant for `lag` first and polls only tenants with lag. The cost is one cheap read per tenant per pass.
- **Push hint, optional.** After an append commits, the `UserDO` sends `{tenant, offset}` to a Cloudflare Queue bound for that group. The queue consumer polls that tenant. A lost or duplicated message only delays or repeats a poll, because the hint carries no event. The send happens after commit and failures are ignored, so the write path does not depend on the queue.

### 4. Broker-class transports

| Transport                        | Where it fits                                                                                                                                        | Verdict                                                                                                                                                                                                                                     |
| -------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Cloudflare Queues                | Hosted edition, as the push hint above. At-least-once, batched, no ordering guarantee across messages, retention measured in days.                   | Use as a wake-up signal only. Never carry event bytes, so no second copy of the log exists.                                                                                                                                                 |
| Redpanda / Kafka                 | Self-hosted and basement-cluster tiers, where many hosts want one tenant's tail. Durable partitions and consumer-group offsets are its native shape. | Acceptable as a projection transport: a single bridge process tails `poll`/`commit` and produces to a topic keyed by tenant. The topic's retention may be short, because any reader can fall back to the journal. Not available on Workers. |
| NATS JetStream                   | Same tiers, lighter to run. Subject naming (`id.<jurisdiction>.<tenant>.log`) matches the namespace discipline Track B recommends.                   | Same verdict as Redpanda. Prefer it for small self-hosted installs. JetStream KV is not a record store.                                                                                                                                     |
| Durable Object WebSocket fan-out | Live subscribers of one tenant (a second device, an open app).                                                                                       | Already the shape of the bridge session. A live subscriber can be a consumer group whose member is the socket, polled on each commit.                                                                                                       |

In every row the rule is the same: the transport holds hints or copies with a bounded lifetime, the cursor of record is `bridge_consumer_groups.committed`, and a reader that loses the transport resumes from that cursor against the journal.

### 5. Retention and trimming

No trimming happens today. If a future retention policy trims the log, it records `trimmed_below` in `bridge_meta`. A `poll` whose cursor is below it fails with `cursor_trimmed` and the group must `seek` to a snapshot offset, the way a Kafka consumer handles `OffsetOutOfRange`. Trimming must never pass the minimum `committed` of a group marked `durable`, which gives an operator a way to keep a log until a mirror has caught up.

### 6. Authority

- A per-tenant group is created by the tenant's own authenticated request (for its devices and apps) or by an operator role.
- Cross-tenant groups are operator roles named in configuration, not created by requests. Their driver reaches tenants only through the registry walk and the internal routes, marked with an internal header that the front door strips, as `HDR_BLOB_HOLDER` is for #29536.
- A group's entries are the tenant's own events, which the reader could already fetch through sync. No new disclosure across tenants is added.

## Related scalability finding

`syncEntries()` returns a tenant's entire sync set on every session (`bridge-session.ts` lines 131, 751, 975). It is linear in the log's size for each session. The offset table gives peer sync a cheaper resume: a peer that last synced at offset N needs only entries after N plus the range reconciliation for the rest. That is a separate change and is listed as slice 5.

## Slices

1. **Offsets.** Add `bridge_log_offsets` to both stores, written in the append transaction, with backfill on first open, and carry it through `d1-rehome.ts` and `canonical()`. Tests: dense offsets, waiting release order, fork rows, rehome continuity, rebuild equality.
2. **Consumer groups.** Table, `poll`/`commit`/`seek`/`lag` on the UserDO and the tenant Worker, with lease expiry and at-least-once tests.
3. **First reader.** Move one existing derived projection onto a group to prove the API. The candidate is the hosted meter rollup for #23109, because it is cross-tenant, tolerates lag and needs a rebuild path.
4. **Push hint.** Optional Cloudflare Queue binding that wakes a group's consumer, gated by configuration and safe to drop.
5. **Offset-aware sync resume.** Let a resuming peer start from an offset instead of the full sync set.
6. **Self-hosted bridge.** A small process that tails a group and produces to NATS JetStream or Redpanda for the self-hosted tier.

## Risks

- **Offset assignment cost.** `max + 1` inside the append transaction is one indexed read. A per-log counter in `bridge_meta` (the D1 store already keeps `arrival` this way) is the fallback if it shows in profiles.
- **Backfill on very large logs.** Assigning offsets to an existing large log in one transaction may exceed a Durable Object's or D1's limits. The backfill must be paged and resumable, and `poll` must refuse until it completes.
- **Lease starvation.** A member that keeps renewing without committing would block its group. Leases are bounded and commits are required to renew past the first batch.
- **Reader cost on idle tenants.** The pull driver's lag check is a read per tenant per pass. At very large tenant counts the push hint becomes necessary, which is why it is designed in from the start.

## 2026-12-23T22-00-00Z Update: slice 1 for the Durable Object store

Slice 1 landed for the Durable Object log (`src/bridge-store.ts`), with three changes from the plan above:

- The column is `log_offset`, because `OFFSET` is an SQL keyword.
- The reservation is lazy: the first ingest batch reserves `1..N` for the `N` entries already in the log, so a fresh object holds no bridge rows until it is used. A schema-time reservation would have made every new migration target look non-empty.
- `bridge_log_offsets` joins `MIGRATED_TABLES`, so a Durable Object to Durable Object migration carries the offsets and the `log_offset*` rows in `bridge_meta` together, and the target numbers on from the source's head.

The D1 store and the D1 rehome copy are the rest of slice 1.

## 2026-12-23T22-40-00Z Update: slice 1 for the D1 store and the rehome

The D1 store (`src/d1-bridge-store.ts`) now numbers its log the same way, and a test checks that both stores give the same offsets for the same batches.

- Each append and first fork notice adds two statements to the batch it already runs, so the offset commits in the same D1 transaction.
- The backfill is one D1 transaction per page and derives the next reserved offset from the rows already numbered, so concurrent writers share no cursor.
- Tenant Worker scripts keep the code they were uploaded with, so an older script can keep appending without offsets. Once the reserved range is full, any entry still without an offset takes the next live one at the next backfill. Its offset can then be later than a newer event's from the same author, only while an older and a newer script write the same tenant during a script re-upload.
- The D1 rehome replays in its own order, then `adoptLogOffsets` replaces the D1 numbering with the source's, so a reader's cursor keeps its meaning across the move. A rehome run again after success adopts again, which is harmless.

## 2026-12-23T23-10-00Z Update: slice 2

`src/log-consumers.ts` (#29595) implements the groups over either store. This step wires them up:

- `src/log-routes.ts` serves `/v1/log`, `/v1/log/groups` and `/v1/log/groups/{group}` (create, state, `poll`, `commit`, `seek`) on the UserDO, behind the front door's binding authentication, for whichever store holds the tenant's log.
- A leased poll returns at most 64 entries and includes each event's id and signed bytes, so a reader needs no peer session.
- `bridge_consumer_groups` is created with the bridge schema in both stores and joins `MIGRATED_TABLES`. The D1 rehome copies each group's cursor, without leases.

Cross-tenant operator groups (section 6) and the push hint (slice 4) are not built yet. The first reader (slice 3) is next.

## 2026-12-24T04:30:00Z Update: slice 3 and slice 5

- **Slice 3 needs a different first reader.** The meter rollup was the planned candidate, but it no longer reads the log. Storage and request counts now come from trigger-kept meters in the UserDO and the D1 log (#29613, #29614), and the cron writes the rollup from those counters in constant time per tenant (#29599, run hourly since #29651). A first reader should instead be a projection that has to see every event: a search index, a feed or the self-hosted bridge of slice 6.
- **Slice 5 is filed as #29679.** The server side is complete: `GET /v1/log` and the group poll already serve entries after an offset with their bytes. What remains is in the native client, `pkgs/id/crates/id-sync/src/bridge_http.rs`. It should resume from a group's committed offset, fall back to the per-author `pull_all`, and decide whether a log poll needs the bridge proof headers or whether the bearer credential suffices.

## 2026-12-24T03:20:00Z Update: slice 5 landed

Slice 5 is done (#29723, closing #29679), and the D1 poll got cheaper along the way (#29709).

- **The native client resumes from an offset.** `id_sync::bridge_http::pull_hosted` polls the group, admits each leased range through the usual pipeline under a new `http/log` topic, and commits only after the local store holds it. `id hosted pull` uses it by default with a group named for the node's ID key.
- **The fallback stays.** A missing group, a busy group, an unnumbered log or a store without log routes falls back to the per-author `pull_all`. When the group is missing, the client reads the log head first, runs the per-author pull, then creates the group at that head. Every entry up to the head is already held, and anything after it is read again from the log, where admission answers repeats as duplicates.
- **No bridge proof on log polls.** The bearer credential suffices, because every entry carries its own signature and passes the same admission as a pull.
- **Poll size is fixed up front.** A member that polls again while it holds a lease gets the same range back, so a poll that overflows the transport's response cap cannot be retried smaller. The client asks for as many entries as the largest events allow inside the cap: 12 at the default bounds.
- **D1 polls take one query.** The leased range is a dense run of offsets, so the D1 store reads the range's bytes with one join (`eventsInOffsetRange`) instead of one query per entry.

Slices 3, 4 and 6 remain.
