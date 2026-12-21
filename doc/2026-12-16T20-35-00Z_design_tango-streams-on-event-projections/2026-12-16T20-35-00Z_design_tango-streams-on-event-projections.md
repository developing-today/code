# Tango's streams and speculative commits, mapped onto our event projections

Issue: #25680 (refs #21513, #18437, #20785). Kind: design note. Companion to `doc/2026-12-16T19-45-00Z_design_shared-log-hole-filling/` (#25659), which covers the CORFU log underneath Tango.

## Intent

#25680 asks how three Tango mechanisms map onto our event-sourced projections: per-object stream partitioning, soft-state view rebuild, and speculative commit-record validation. The Drive supplement it names is not in this repository. This note works from the Tango paper (Balakrishnan et al., SOSP 2013) and from the code on `main` at the time of writing.

**Verified when:**

- Each Tango mechanism is matched to our code that does the same job, with a file reference, or the note says where ours differs and why.
- The one cost risk found is stated with enough detail to open an issue against it.

A reviewer checks the citations against `main`. This note changes no behaviour.

## 1. Tango, in the parts that matter here

- **Objects are views over a shared log.** A Tango object has an in-memory view. That view is soft state: it is rebuilt by replaying the object's entries from the CORFU log. Checkpoint entries in the log bound how much has to be replayed.
- **Streams partition the log by object.** Each object's updates form a stream inside the one shared log. A client replays only the streams of the objects it hosts. A multiappend writes one entry into several streams at one log position, so a cross-object update is atomic.
- **Speculative transactions with commit records.** A client runs a transaction against its local views and records the version it read for each object. The version is the log position of the object's last update. The client then appends a commit record carrying the read set and the write set. Every client that replays the log checks the read versions at the commit record's position, so they all reach the same commit or abort decision without talking to each other. A client that does not host every object in the read set waits for a decision record, which the transaction's originator appends.

The common idea is that the log is the only authority. A decision is a pure function of the log prefix, so any replica that replays the prefix reaches it independently.

## 2. Our equivalents

Our event layer has no single totally ordered log. Each author keeps a signed chain, and events name the events they follow through `after` hashes. Projections are computed from the set of events, not from one log order. Within that difference, all three Tango mechanisms have counterparts.

| Tango                             | Ours                                                                                                                                                                                                                                                                                                                                                                                                       | Where                                                                                                                                                                                       |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Per-object stream                 | **Per-group index.** Each stored event carries at most one group (`meta.group: Option<Hash>`). The store keeps a `groups` multimap from group hash to event positions, so a group's events can be read without scanning the others.                                                                                                                                                                        | `crates/id-events/src/event_store/mod.rs` (table list in the module docs; `group_members`, around line 1015)                                                                                |
| Multiappend across streams        | **None.** An event belongs to at most one group. A change that spans groups is two events with no atomic link between them.                                                                                                                                                                                                                                                                                | same                                                                                                                                                                                        |
| Soft-state view rebuilt by replay | **The group fold.** `fold` computes every group's state from the whole set of events. Ties are broken first by causal order, then by smaller event ID, so the result does not depend on arrival order. Graph live subscriptions also keep their materialized views as soft state, one per security boundary (`VisKey`), and a query feed refreshes by re-evaluating and diffing.                           | `crates/id-events/src/groups/fold.rs` (module docs; `fold`, around line 384); `crates/id-core/src/graph/live_sub.rs`; `crates/id-core/src/graph/live_query.rs` (`refresh`, around line 247) |
| Commit record checked at replay   | **Record first, fold decides.** The group log writes every event, including ones the fold refuses. The fold then decides each event's effect deterministically. Set rules (member cap, dissolve) are judged against the state built by earlier events in canonical order, and authority at the event's own causal past. A refused event is a no-op that is still "decided", like an aborted commit record. | `crates/id-groups/src/groups/log.rs` (module docs; `record`, around line 168); `fold.rs` lines 1 to 17 and the refusal type (around line 47)                                                |
| Decision record for partial hosts | **Not needed.** Every node that holds a group's events can fold the whole group. Nothing is decided against objects a node does not hold.                                                                                                                                                                                                                                                                  | —                                                                                                                                                                                           |

### Where ours goes further than Tango

Tango's decisions rely on one total order. Ours must give the same answer for any arrival order of a causally ordered set. Concurrent events are therefore ordered by ID, so the lower ID wins a contested place. Delegation is decided in rounds: each round judges events against the set that took effect in the round before, until a round reproduces its own set (`fold.rs` lines 19 to 22). This fixed point replaces the total order that Tango's read-set check depends on.

## 3. The cost risk: no checkpoints

Tango bounds rebuild cost with checkpoint entries. Our group log has none.

- `GroupLog::projection` folds the whole event list each time it is called.
- `GroupLog::record` clones the full event list, appends the new event and folds the whole list to decide the new event's effect.

Recording n events one at a time therefore costs O(n²) fold work over the log's life, and every projection read costs O(n). Group logs are small today, so this does not hurt yet. It will start to hurt for a long-lived, busy group.

The Tango-shaped remedy fits our determinism rule. Store a **projection checkpoint**: the folded state plus the set of event IDs it covers (its frontier). A later fold starts from the checkpoint and replays only the events outside it. This is valid only when no new event is causally earlier than, or concurrent with, an event inside the checkpoint. That condition can fail: a late event concurrent with checkpointed events, or a strong remove that changes an earlier round, would change decisions the checkpoint already made. When it fails, the fold must fall back to a full rebuild. A checkpoint is also only a cache. It is never signed into the log as authority, because the event set stays the source of truth.

## 4. Gaps this note leaves open

- **Cross-group atomicity.** We have no multiappend. Any feature that must change two groups together, such as moving a member between groups, needs its own design. That design would be either a single event whose effect is judged in both groups' folds, or a two-phase pair with an explicit abort rule.
- **Projection checkpoints.** Section 3 describes the shape. Implementing it needs a benchmark showing the cost first, and a test proving that a checkpointed fold equals a full fold for every arrival order, including late concurrent events.
