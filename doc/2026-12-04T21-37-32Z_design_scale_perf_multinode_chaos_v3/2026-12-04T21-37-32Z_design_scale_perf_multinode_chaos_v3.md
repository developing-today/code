# Scale & performance hardening — v3 multi-node chaos outline

Design outline for [#6306](https://github.com/developing-today/code/issues/6306), under the Phase 14 core topic [#6281](https://github.com/developing-today/code/issues/6281) and plan-of-record epic [#6312](https://github.com/developing-today/code/issues/6312). It extends the v1 stress program and v2 growth policy with deterministic multi-node failure and recovery scenarios.

**Status:** design and implementation breakdown; no production behavior changes are authorized by this record. The linked implementation issues define bounded work and named model oracles.

## Entry condition and v2 evidence

The #6306 entry condition is met: the v2 growth-policy design is written and merged in [PR #19840](https://github.com/developing-today/code/pull/19840). Its source record is [`2026-12-04T21-02-40Z_design_scale_perf_growth_policy_v2.md`](../2026-12-04T21-02-40Z_design_scale_perf_growth_policy_v2/2026-12-04T21-02-40Z_design_scale_perf_growth_policy_v2.md).

The v2 design keeps `JournalAckMode::Sync` as the default, retains the 64 MiB journal hard cap, adds a future soft byte trigger, and separates per-world journal budgets from host-wide and per-session pressure. The threshold and metrics follow-ups are tracked separately in #19835 and #19836; both remain open. The 100x server-class measurement is #13088 and remains separate. These measurements do not block correctness tests for partition, process death, or lag: this outline chooses no new performance threshold and injects deterministic failures at protocol boundaries.

## Existing replication contract

The design uses the current journal and replication guarantees as fixed inputs:

- A world has one authoritative writer journal. In default `JournalAckMode::Sync`, append acknowledgement follows `sync_data`; the `Batched` and `Async` modes expose their distinct bounded loss windows. Chaos oracles use `Sync` unless a scenario explicitly measures a relaxed mode. See `pkgs/id/crates/id-worlds/src/world/journal.rs:1470-1561`.
- The writer actor subscribes to durable updates before it captures the journal snapshot, so an append cannot land between the snapshot cut and subscription. Appends are delivered after durable journal writes; compaction or a header change emits a reset snapshot. See `pkgs/id/crates/id-worlds/src/world/actor.rs:2188-2235, 2363-2379` and `pkgs/id/crates/id-worlds/src/world/mod.rs:1445-1455`.
- Replication frames are signed by a pinned source, bind a fresh session nonce, chain exact journal-entry bytes with a cursor digest, and are bounded by frame and payload limits. Snapshot and tail batches complete only at a signed terminal frame. A compaction/header change rebases the cursor and requires a snapshot. See `pkgs/id/crates/id-worlds/src/world/replication.rs:34-62, 1020-1155`.
- A `DurableReceiver` begins each session with a snapshot, stages snapshot/tail bytes until terminal commit, atomically replaces a snapshot or appends a tail, and keeps the last committed cursor when a session is abandoned. Interrupted tail appends are rolled back from the durable append-pending record on open. See `pkgs/id/crates/id-worlds/src/world/replication_receiver.rs:305-441, 463-535, 624-657`.
- The replication network sender terminates a lagged broadcast session with the skipped-update count; reconnecting starts from a new snapshot. It does not silently continue from a gap. See `pkgs/id/crates/id-worlds/src/world_replication_net.rs:167-218`.
- A restored replica is read-only. The writer-signed admission lease primitive exists, but its session-admission enforcement is explicitly not part of the current replica serving path. Chaos tests must not promote a replica to a writer or treat a lease as a multi-writer protocol. See `pkgs/id/crates/id-worlds/src/world/replica.rs:1-25, 226-253`.

The v2 checkpoint contract is also part of the oracle: compaction builds and syncs a complete sibling file, renames it, then syncs the parent directory; before rename the old journal remains authoritative, and after a successful compaction the new journal is a durable sync point. See `pkgs/id/crates/id-worlds/src/world_store.rs:813-875`.

## Design decisions

### One writer remains authoritative

Each chaos fixture has one source journal and one or more read-only replicas pinned to that source. A partition does not create a second writer, merge two histories, or change authorization. A replica serves only its verified committed journal and rejects mutations. Healing resumes by opening a fresh session and sending a snapshot, followed by tails.

### Acknowledgement and replication commit are different facts

The source's `JournalAckMode` defines local acknowledgement. The replication protocol is one-way: the sender does not receive a durable commit acknowledgement from each replica. The model therefore records two separate positions:

1. `writer_durable_cursor`: the latest source entry acknowledged under the selected journal mode.
2. `replica_committed_cursor`: the latest replica cursor installed after a valid terminal frame.

With the default `Sync` mode and source storage intact, a writer-process restart must replay every locally acknowledged event exactly once. A replica never exposes staged bytes before terminal commit. If the writer's persistent storage is permanently lost while a replica is behind, the current protocol only guarantees recovery through that replica's last committed cursor; a zero-loss guarantee across destruction of the sole writer disk requires a separate replicated-ack protocol. The chaos report must state that boundary instead of implying a remote commit acknowledgement that does not exist.

### No automatic failover or multi-master merge

During partition or writer outage, a replica stays read-only. The public backstop and a local node use the same journal and replication semantics. Restoring connectivity does not select a new writer or reconcile divergent write histories; it verifies the pinned source and replaces or advances the replica from that source's signed journal.

### Deterministic, host-independent failure injection

Scenarios run offline against temporary journals and deterministic event/program inputs. They use explicit fault points, not elapsed-time sleeps or a named server-class host. The test harness records exact journal bytes, source and replica cursors, staged transfer state, and the canonical restored world state at each cut. Throughput thresholds and the 10x/100x limits remain in their v2 measurement issues.

## Multi-node model and common oracle

The shared model represents:

- one writer with a file journal and an ordered source cursor;
- two replicas, each with its own `DurableReceiver`, committed journal, cursor, and uncommitted staged batch;
- one bounded, ordered feed per receiver, with explicit pause, partition, resume, drop, and process-restart actions;
- a signed frame stream with terminal markers and session nonces;
- source acknowledgements and replica commits as separately recorded facts.

The model derives `source_state_hash` and `replica_state_hash` from restored `WorldCore` records, current sequence, participant/presence state, active program snapshot/replay result, and the verified journal cursor. At a shared cursor, restored state and exact journal bytes must match. A test must name the transition it checks: source append, source sync acknowledgement, frame staged, terminal received, replica commit, source/replica restart, or reconnect snapshot commit.

For each scenario, the named oracle is:

1. No `JournalAckMode::Sync` writer-acknowledged entry disappears from a recovered writer journal whose durable storage survives.
2. A replica's visible journal and state hash advance only at a terminal commit; an interrupted batch leaves the prior committed cursor and state intact.
3. After the source is reachable and a fresh snapshot+tail transfer reaches terminal, every replica matches the source snapshot cut exactly; no journal entry is duplicated or applied twice.
4. A lag, rejected signature, wrong source, corrupt cursor, or missing terminal is an explicit failed session with a measured cursor gap, never silent success.
5. Replica mutation attempts remain refused throughout partition, restart, and recovery.

## Scenario outline

### A. Partition and heal

Start with one writer and two replicas committed at cursor `C0`. Partition one replica while the writer appends `E1..En` under sync acknowledgement. The connected replica advances through terminal commits; the partitioned replica retains `C0`. On heal, resume with a new nonce and a complete writer snapshot; then deliver new tails while the feed remains under its bounded capacity.

Inject cuts after the initial snapshot frame, between snapshot chunks, after a tail frame but before terminal, and immediately after terminal commit. A dropped terminal must leave the replica at its previous cursor. A repeated snapshot must replace the journal with the same exact bytes, not append it a second time. A reset caused by compaction or header-version bump must rebase the cursor and recover through the new snapshot before accepting tails.

**Oracle:** after each commit point, the replica equals the writer snapshot cut for its cursor. During the partition it does not claim `E1..En`; after healing it reaches the source cursor exactly once. The source's sync-acknowledged journal retains all entries if its storage is intact.

### B. Host death mid-session

Exercise writer-process and replica-process failure at the protocol/durability boundaries:

- writer append after local sync but before its next replication update;
- writer after publishing an update but before the replica's terminal commit;
- replica after the first snapshot/tail chunk, before terminal;
- replica after writing the append-pending record and after a partial tail write;
- replica after tail fsync but before removing the append-pending record;
- writer checkpoint before sibling-file sync, before rename, and after rename but before parent-directory sync;
- replica snapshot install before rename and after rename but before directory sync.

Restart from the actual on-disk journal/pending/install artifacts. Writer recovery must replay its durable source journal. Replica recovery rolls an interrupted append back to the recorded pre-append length, discards staged in-memory transfer state, validates the committed chain, and then reconnects by snapshot. A completed rename may yield the complete replacement journal; a pre-rename failure keeps the old journal. No restart path may expose a partial journal or apply a committed entry twice.

**Oracle:** compare pre-crash and post-restart source journal bytes and restored state; compare the replica's committed cursor to the last durable terminal before the crash; after reconnect, compare exact journal and state hash at the new terminal. Explicitly report the writer-disk-loss case as bounded by the latest replica commit, not as source-acknowledged zero-RPO.

### C. Replica lag under load

Slow one receiver while the writer emits a deterministic sequence beyond its bounded broadcast history. The sender must end the lagged session with the exact skipped-update count. The replica keeps its last committed cursor, and the next session starts with a new snapshot and terminal before live tails resume. A second, non-lagged replica continues; the delayed replica may not affect its cursor or make the source wait unboundedly.

Record source ack cursor, each receiver's terminal-committed cursor, skipped-update count, staged bytes, reconnect count, and time-to-catch-up. Use the metrics interface from #19835 when it lands, but correctness does not depend on an unmeasured host-wide threshold. The 64 MiB staged transfer bound remains an explicit refusal boundary; this outline does not raise it.

**Oracle:** the slow receiver never reports data beyond its terminal cursor; after a complete fresh snapshot it matches the source at that cut. The healthy receiver progresses independently. Any pressure or refusal is visible and bounded.

## Implementation breakdown

The shared fault/model interface is a true common input. Scenario children depend on it; after it lands, the three scenario slices can run in parallel on separate test files. None depends on #13088 or on numeric thresholds from #19835/#19836.

1. **[#19878, task 27540] Shared deterministic replication-chaos harness.** Own a test-support module that constructs one writer and two file-backed receivers, signs frames, delivers them through a controllable bounded link, records source/replica cursors and restored state hashes, and exposes named crash/cut actions. The harness itself proves normal snapshot+tail convergence and that its counters distinguish source ack from replica terminal commit.
2. **[#19879, task 27539] Partition/heal and reset recovery.** Use the harness for mid-snapshot, mid-tail, reconnect, repeated-snapshot, compaction-reset, and header-bump cases. Prove the partitioned replica remains at its committed cursor and converges to the exact source cut after terminal commit.
3. **[#19880, task 27541] Writer/replica process-death boundaries.** Use the harness plus file-backed artifacts to exercise writer restart, replica staged-session loss, append-pending rollback, and snapshot/compaction replacement boundaries. Prove the exact permitted pre/post state, including the writer-storage-loss limitation above.
4. **[#19881, task 27538] Replica lag and bounded catch-up.** Use the harness to overflow the replication broadcast buffer, assert the lagged-session termination and per-replica independence, then prove a fresh snapshot catches the lagging replica up without duplication.

**Dependency edges:** #19879, #19880, and #19881 are native sub-issues of #6306 and each has a native `blocked_by` edge to #19878. Queue tasks 27539, 27541, and 27538 are blocked on shared-harness task 27540. After #19878 lands, the three scenario issues are independent and may run in parallel. No child is blocked by #19835, #19836, or #13088: they supply performance/threshold evidence but not a prerequisite for the bounded correctness oracle.

## Boundaries and open questions

- The single-writer and journal-authority model is held constant. A quorum/replicated-ack design, multi-writer merge, or promotion of a replica is not designed here.
- The exact loss window for `Batched` and `Async` acknowledgement modes remains the mode's documented local window. The main chaos guarantee uses `Sync`; add a separate mode row only if an issue explicitly asks to characterize the relaxed modes.
- The scope does not choose a larger host/member ceiling, soft byte threshold, or numeric lag-time target. Those require the v2 measurements and host-class evidence.
- #13088's server-class 100x run does not gate deterministic fault correctness; the model is hostable locally and does not claim a production throughput number.

## Sources

- V2 policy: `doc/2026-12-04T21-02-40Z_design_scale_perf_growth_policy_v2/2026-12-04T21-02-40Z_design_scale_perf_growth_policy_v2.md`.
- V1 stress scope and measured limits: `doc/2026-11-23T07-53-00Z_design_scale_perf_stress_v1/2026-11-23T07-53-00Z_design_scale_perf_stress_v1.md`.
- Source acknowledgement modes and journal contract: `pkgs/id/crates/id-worlds/src/world/journal.rs:1470-1605`.
- Atomic file journal append and compaction: `pkgs/id/crates/id-worlds/src/world_store.rs:650-875`.
- Snapshot-before-tail feed, signed source pinning, terminal commit, and cursor: `pkgs/id/crates/id-worlds/src/world/replication.rs` and `pkgs/id/crates/id-worlds/src/world_replication_net.rs:150-219`.
- Durable staging, reconnect, rollback, and crash recovery: `pkgs/id/crates/id-worlds/src/world/replication_receiver.rs:305-535, 624-657`.
- Read-only replica and admission-lease boundary: `pkgs/id/crates/id-worlds/src/world/replica.rs:1-25, 226-253`.
