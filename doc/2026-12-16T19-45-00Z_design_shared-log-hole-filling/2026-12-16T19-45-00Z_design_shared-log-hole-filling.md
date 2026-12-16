# Shared-log projection and hole filling: CORFU against our ordered logs

Issue: #25659 (refs #21513, #18437, #20785). Kind: design note.

## Intent

#25659 asks for a cross-reference of CORFU's decoupled sequencer and hole-filling protocol with our own ordered logs. It should document how each log behaves when a writer crashes partway through an append, and whether a crash can block the log's tail.

The source supplement named in the issue (`research-supplement-corfu-nsdi2012-…-21513-b155-v1`) lives in a Drive batch and is not in this repository. This note works from the CORFU paper itself and from the code on `main` at the time of writing.

**Verified when:** each ordered log below is placed in one of CORFU's two failure classes ("hole" or "stalled writer") with a file and line reference, every mitigation named here exists in the code it cites, and the rules in section 4 are concrete enough to judge a future design against. A reviewer checks the citations against `main`. This note changes no behaviour, so there is no test to run.

## 1. What CORFU does, in the parts that matter here

CORFU (Balakrishnan et al., NSDI 2012) is a shared log spread over a cluster of flash units.

- **Projection.** A projection maps each log position to a replica set of flash pages. It is versioned by an epoch.
- **Decoupled sequencer.** A sequencer hands out the next free position as a token. The token is soft state, not a durability point. The client then writes the entry itself, directly to the replica set for that position, using chain replication.
- **Write-once pages.** Each position can be written exactly once. A second write to the same position fails.
- **Holes.** If a client takes a token and crashes before writing, that position stays empty. Readers that consume the log in order stop at the empty position. This is the tail-blocking problem.
- **Hole filling.** After a timeout, any client may fill the position with a junk entry. Because pages are write-once, either the slow writer or the filler wins, never both. Readers skip junk.
- **Reconfiguration.** To change the projection, for example to replace a failed unit or the sequencer, the cluster seals the current epoch on every unit. Units then refuse writes tagged with the old epoch. A new sequencer rebuilds the tail from what the units actually hold, never from the old sequencer's memory.

The essential trade is this: CORFU splits **ordering** (the sequencer) from **writing** (the client) to get throughput. That split is what creates holes, and hole filling plus epoch sealing is the price paid for it.

## 2. Our ordered logs, classified

None of the logs below separates the position reservation from the durable write in a way that readers can observe. So none can form a CORFU hole. Their crash risk is the other class: a writer that stops, holding exclusive authority over the tail.

| Log                                                                          | Who orders                                                                                                     | Who writes                                                         | Hole possible?                                                                                                                                                           | Crash risk and current mitigation                                                                                                                                                                                                                                                                                                                                                                                                     |
| ---------------------------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------- | ------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Addressable live streams (`pkgs/id/crates/id-core/src/stream_record.rs`)     | The authorized signer: the creator, or the one namespace-configured `sequencer` (line 845, check at line 1058) | The same signer                                                    | No. `append_chunk` (around line 935) accepts a record only at exactly `current_seq` and chained to the head (`SequenceGap`, `ChainBreak`). There is no reservation step. | A stopped signer stalls the stream. The stream can be paused, aborted or expired (`StreamState`, line 178). There is no hand-over of sequencer authority within a stream.                                                                                                                                                                                                                                                             |
| Federation envelope outbox (`pkgs/id/crates/id-sync/src/envelope_outbox.rs`) | The single owning server, under a mutex                                                                        | The same server, one JSON line per change, synced before it counts | No. Single writer, append under lock.                                                                                                                                    | A line cut short by a crash was never acknowledged and is dropped on open (module docs, lines 1 to 6). This is ordinary WAL torn-tail truncation.                                                                                                                                                                                                                                                                                     |
| Fleet task queue (`pkgs/fleet/crates/fleet-queue/src/turso_queue/`)          | The Turso/libSQL primary, in transactions                                                                      | The same primary                                                   | No. Claims are conditional updates on the primary.                                                                                                                       | A crashed worker holds a claimed row until `lease_until`. `expire_leases` (`core.rs`, around line 2212) returns the row to `queued` (or fails it at the attempt cap) with an update that re-checks `status = 'claimed' AND lease_until < ?`. A worker that wakes up late is fenced by `HOLDER_GUARD` (`lifecycle_flow.rs`, line 233), which requires the same `worker_id`, `claimed_at`, `lane_id` and `attempts` it originally read. |
| Fleet KV (`doc/2026-11-23T12-45-00Z_design_fleet_kv/`)                       | A central transaction sequencer on the libSQL primary, per key                                                 | The same primary                                                   | No. The sequencer is the durability point.                                                                                                                               | The primary is a single point of failure. The design accepts this for v1 and covers it with backup and restore, not failover.                                                                                                                                                                                                                                                                                                         |
| Walk sync responder (`doc/2026-12-13T00-24-00Z_component_walk_durability/`)  | The replica lock holder                                                                                        | A bounded write-through writer, one commit in flight per replica   | No. The receipt is sent only after the index flush.                                                                                                                      | A failed writer stops the command, and anti-entropy retries from the last committed state after restart.                                                                                                                                                                                                                                                                                                                              |

The fleet queue is the closest analogue to CORFU, and it already carries both of CORFU's mitigations in another form:

- **Lease expiry plays the role of the hole-filling timeout.** Any sweeper may expire the lease, and the conditional update means that only one of them wins.
- **The holder guard plays the role of the epoch seal.** A late completion from a superseded claim matches no row and changes nothing.

## 3. Where a hole could appear in future work

Two pieces of planned work move toward CORFU's split. Both should be checked against section 4 when they are built.

- **Group commit for journal tips.** The supplement `doc/2026-12-11T10-25-00Z_research_supplement-journal-tip-contention-name-caching/` proposes that a hub sequencer batch validated intents over a 1 to 5 ms window into one appended block with one `fsync` and one signature. If an intent is given a visible sequence number when it enters the batch, and the block then fails to commit, readers would see a reserved number with no entry behind it. That is a CORFU hole.
- **Multiwriter streams with more than one writer per sequence.** The current stream design has the sequencer sign every chunk, so it never hands a position to another writer. A design where the sequencer assigns positions and other writers sign the chunks would reintroduce holes.

## 4. Rules for ordered logs

These rules apply to any new log, or to any change in how an existing log is ordered.

1. **Assign at commit, not at intake.** A position becomes visible to readers only when its entry is durable. A batching sequencer numbers entries when the batch commits, not when an intent arrives.
2. **If ordering must be split from writing, positions are write-once and fillable.** After a bounded timeout, any reader or sweeper may write a signed skip record at a stale position. The first write wins, and readers treat a skip record as an empty step, never as data. Unsigned or unauthenticated fills are not allowed, because a fill is itself a write into someone else's history.
3. **Authority changes go through a fence.** Changing who may order a log (a new sequencer, a reclaimed claim, a new projection) records a new epoch or generation first. Writes that carry the old generation are refused afterwards. The fleet queue's `HOLDER_GUARD` is the house pattern.
4. **Rebuild the tail from durable state.** After losing an ordering authority, the replacement reads the highest durable position. It never trusts a counter that lived only in the lost authority's memory.
5. **Torn tails are truncated, never repaired.** An entry that was not fully synced was never acknowledged, so dropping it on open is correct. Guessing its content is not.

## 5. Gaps this note leaves open

- **Stream sequencer hand-over.** If a stream's only sequencer is lost, the stream can only be aborted or left to expire. Rotating authority under rule 3 would need a signed descriptor generation. It belongs with the multiwriter stream work, not in this note.
- **Group commit.** No group-commit sequencer exists in the code yet. When one is built, its tests should show that a failed batch leaves no visible sequence numbers (rule 1).
