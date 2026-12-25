//! Loadgen-core workloads for the world bench harness (#5891):
//! `journal_append_fsync`, `checkpoint_compaction`, `guest_replay`,
//! `session_fanout`, and `hot_world_sustained` (#18847, cliff 1).
//!
//! Split from `world_bench.rs` for the production-line guard
//! (#19013, slice S5), following the same pattern as
//! `world_bench/stress.rs` (#13057). Each workload is a loadgen
//! target implemented as direct core calls on the `InProcess`
//! surface; the bench driver in the parent module calls the
//! `bench_*` entry points below. Shared harness helpers (event
//! constructors, the counting guest, the seed, histogram helpers)
//! stay in the parent and are reached through `super::`.

use super::*;

/// The `journal_append_fsync` workload on the loadgen core (#5891
/// step 1): one actor, a single-family journal-append mix, the
/// `InProcess` surface as direct `FileJournal` calls.
struct AppendTarget {
    dir: PathBuf,
    rep: usize,
}

struct AppendSession {
    journal: FileJournal,
    seq: u64,
}

impl loadgen::Target<AppendSession> for AppendTarget {
    fn connect(
        &mut self,
        _seed: u64,
        _actor: &loadgen::Actor,
    ) -> Result<AppendSession, loadgen::OpError> {
        let path = self.dir.join(format!("append-{}.jsonl", self.rep));
        self.rep += 1;
        let (journal, _) = FileJournal::open(&path, "bench-append")
            .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
        Ok(AppendSession { journal, seq: 0 })
    }

    fn execute(
        &mut self,
        session: &mut AppendSession,
        op: loadgen::OpKind,
        _payload: &[u8],
    ) -> Result<Duration, loadgen::OpError> {
        match op {
            loadgen::OpKind::JournalAppend => {
                session.seq += 1;
                let start = Instant::now();
                session
                    .journal
                    .append(&JournalEntry::Committed {
                        event: chat_event(session.seq, "benchmark chat payload"),
                    })
                    .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
                Ok(start.elapsed())
            }
            other => Err(loadgen::OpError::Unsupported(other)),
        }
    }

    fn disconnect(&mut self, session: AppendSession) -> Result<(), loadgen::OpError> {
        black_box(session.journal);
        Ok(())
    }
}

pub fn bench_journal_append(dir: &PathBuf, entries: u64, reps: usize) -> Result<Vec<f64>> {
    let mut target = AppendTarget {
        dir: dir.clone(),
        rep: 0,
    };
    let mut samples = Vec::new();
    for _ in 0..reps {
        let summary = loadgen::run(
            &mut target,
            &loadgen::RunSpec {
                seed: BENCH_SEED,
                workload: loadgen::Workload {
                    name: "journal_append_fsync".to_owned(),
                    mix: loadgen::MixTable::single(loadgen::OpKind::JournalAppend),
                    ops_per_actor: entries,
                    warm_up_ops: 0,
                    payload_bytes: 0,
                },
                profile: loadgen::Profile::honest("bench"),
                scale: "S0".to_owned(),
                surface: loadgen::Surface::InProcess,
                actors: 1,
                operator_allows_remote: false,
            },
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        let stats = summary.stats(loadgen::OpKind::JournalAppend);
        samples.push(stats.total().as_secs_f64() * 1e6 / entries as f64);
    }
    Ok(samples)
}

/// The `checkpoint_compaction` workload on the loadgen core: the
/// journal fill is session setup (untimed, as before); the measured
/// operation is the single compaction.
struct CompactTarget {
    dir: PathBuf,
    entries: u64,
    rep: usize,
}

struct CompactSession {
    journal: FileJournal,
    compacted: Vec<JournalEntry>,
}

impl loadgen::Target<CompactSession> for CompactTarget {
    fn connect(
        &mut self,
        _seed: u64,
        _actor: &loadgen::Actor,
    ) -> Result<CompactSession, loadgen::OpError> {
        let path = self.dir.join(format!("compact-{}.jsonl", self.rep));
        self.rep += 1;
        let (mut journal, _) = FileJournal::open(&path, "bench-compact")
            .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
        for seq in 1..=self.entries {
            journal
                .append(&JournalEntry::Committed {
                    event: chat_event(seq, "benchmark chat payload"),
                })
                .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
        }
        // The set a real compaction writes: header + participants +
        // checkpoint, far smaller than the journal it replaces. 64
        // stand-in entries keep the payload honest without building
        // a full checkpoint state here.
        let compacted: Vec<JournalEntry> = (1..=64)
            .map(|seq| JournalEntry::Committed {
                event: chat_event(seq, "checkpoint stand-in payload"),
            })
            .collect();
        Ok(CompactSession { journal, compacted })
    }

    fn execute(
        &mut self,
        session: &mut CompactSession,
        op: loadgen::OpKind,
        _payload: &[u8],
    ) -> Result<Duration, loadgen::OpError> {
        match op {
            loadgen::OpKind::JournalCompact => {
                let start = Instant::now();
                session
                    .journal
                    .compact(&session.compacted)
                    .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
                Ok(start.elapsed())
            }
            other => Err(loadgen::OpError::Unsupported(other)),
        }
    }

    fn disconnect(&mut self, session: CompactSession) -> Result<(), loadgen::OpError> {
        black_box(session.journal);
        Ok(())
    }
}

pub fn bench_compaction(dir: &PathBuf, entries: u64, reps: usize) -> Result<Vec<f64>> {
    let mut target = CompactTarget {
        dir: dir.clone(),
        entries,
        rep: 0,
    };
    let mut samples = Vec::new();
    for _ in 0..reps {
        let summary = loadgen::run(
            &mut target,
            &loadgen::RunSpec {
                seed: BENCH_SEED,
                workload: loadgen::Workload {
                    name: "checkpoint_compaction".to_owned(),
                    mix: loadgen::MixTable::single(loadgen::OpKind::JournalCompact),
                    ops_per_actor: 1,
                    warm_up_ops: 0,
                    payload_bytes: 0,
                },
                profile: loadgen::Profile::honest("bench"),
                scale: "S0".to_owned(),
                surface: loadgen::Surface::InProcess,
                actors: 1,
                operator_allows_remote: false,
            },
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        let stats = summary.stats(loadgen::OpKind::JournalCompact);
        samples.push(stats.total().as_secs_f64() * 1e6);
    }
    Ok(samples)
}

/// The `guest_replay` workload on the loadgen core: building the
/// journal is session setup; the measured operation is one
/// restore + replay of the whole journal (a journal read).
struct ReplayTarget {
    events: u64,
}

struct ReplaySession {
    journal: Vec<JournalEntry>,
    events: u64,
}

impl loadgen::Target<ReplaySession> for ReplayTarget {
    fn connect(
        &mut self,
        _seed: u64,
        _actor: &loadgen::Actor,
    ) -> Result<ReplaySession, loadgen::OpError> {
        // Build the journal once: world created, one participant
        // issued, then N committed input events — the committed
        // kind restore() actually puts in the replay list after a
        // restart. (Committed chat is applied to core state
        // directly and never replayed, which is how the slice-2
        // baseline came to measure an empty guest pass; #1403.)
        let journal = build_replay_journal("bench-replay", self.events)
            .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
        Ok(ReplaySession {
            journal,
            events: self.events,
        })
    }

    fn execute(
        &mut self,
        session: &mut ReplaySession,
        op: loadgen::OpKind,
        _payload: &[u8],
    ) -> Result<Duration, loadgen::OpError> {
        match op {
            loadgen::OpKind::JournalRead => {
                let start = Instant::now();
                let restored = WorldCore::restore(
                    "bench-replay",
                    WorldLimits::default(),
                    session.journal.clone(),
                )
                .map_err(|e| loadgen::OpError::Failed(format!("restore: {e:#}")))?;
                let mut guest = CountingProgram::default();
                for event in &restored.replay {
                    guest
                        .update(event)
                        .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
                }
                // The guest must have seen every committed event: an
                // empty or short replay is a harness bug (#1403
                // shipped a baseline whose guest saw zero events),
                // never a timing to record.
                if guest.seen != session.events {
                    return Err(loadgen::OpError::Failed(format!(
                        "guest replay saw {} of {} committed events",
                        guest.seen, session.events
                    )));
                }
                let elapsed = start.elapsed();
                black_box(guest.seen);
                black_box(restored.replay.len());
                Ok(elapsed)
            }
            other => Err(loadgen::OpError::Unsupported(other)),
        }
    }

    fn disconnect(&mut self, _session: ReplaySession) -> Result<(), loadgen::OpError> {
        Ok(())
    }
}

/// Build the replay fixture journal for `world_id`: header,
/// capability issuance, then `events` committed input events. The
/// fixture-construction shape of `guest_replay` (#1403/#8316),
/// shared with the cliff-3 long-history workload below.
fn build_replay_journal(world_id: &str, events: u64) -> Result<Vec<JournalEntry>> {
    let mut core = WorldCore::new(world_id, WorldLimits::default())?;
    let (participant, _token) = core.issue_capability(
        "bench",
        WorldScopes::GUEST,
        CapabilityBounds {
            expires_at: None,
            uses: None,
        },
    )?;
    let mut journal: Vec<JournalEntry> = vec![JournalEntry::Created {
        world_id: world_id.to_owned(),
        version: 1,
    }];
    // The Issued entry is constructed from the minted participant's
    // public fields, exactly as in `guest_replay`'s session setup:
    // restore validates each committed event against the
    // participant's guest scopes (JOIN|CHAT|INPUT, #8316).
    journal.push(JournalEntry::Issued {
        participant,
        digest: "0".repeat(64),
        scopes: WorldScopes::GUEST.bits(),
        parent: None,
        expires_at: None,
        uses: None,
        used: 0,
        subject: None,
        issued_at: None,
    });
    for seq in 1..=events {
        journal.push(JournalEntry::Committed {
            event: input_event(seq, "replay me"),
        });
    }
    Ok(journal)
}

/// Cliff 3 of the six-cliff programme (#18847): journal validation
/// and replay at long history. `guest_replay` measures one restore +
/// replay at 10⁴ entries; this workload sweeps the chapter's
/// discriminating sizes (10⁵ / 10⁶ / 10⁷ entries, selected with
/// `ID_BENCH_REPLAY_ENTRIES`; `--quick` runs 2,000) and splits the
/// phases the chapter's caveat left merged: fixture construction,
/// restore (journal validation + fold), and replay (the guest pass
/// over the restored events) are timed separately.
///
/// The checkpoint-position axis is measured as a tail-length sweep:
/// restore is also timed over journal prefixes whose committed
/// tails are 1% and 10% of the full history — the tail a checkpoint
/// cadence leaves behind is what restore pays for, and this fixture
/// carries no checkpoint entries (the harness cannot construct the
/// current checkpoint form outside `id-worlds`; see the bench
/// header's `stress_join` note), so tail length is the honest
/// measurable axis.
///
/// Oracle: the counting guest must see every committed event (the
/// #1403 guard) and the FNV digest of the restored replay must
/// equal the digest of the fixture's committed events — the
/// `hash_equal` pattern of cliff 1's profile line.
pub fn bench_journal_replay_long(quick: bool) -> Result<()> {
    let entries: u64 = if quick {
        2_000
    } else {
        mw_env("ID_BENCH_REPLAY_ENTRIES", 1_000_000) as u64
    };
    // Restore charges every journal entry against the world's
    // logical memory budget (#557): at the default 64 MiB ceiling
    // (`RuntimeLimits::default().total_memory_bytes`) a history of
    // this shape is refused just under 10⁶ entries — measured
    // firsthand: "67108775 charged + 199 requested exceeds the
    // 67108864-byte logical budget". That refusal is the cliff's
    // location under default limits; to measure restore/replay
    // cost *past* it, this workload restores under an explicitly
    // sized server ceiling (256 B per entry of headroom) and
    // records the budget on every profile line, so a curve point
    // never silently mixes two budgets.
    let memory_budget_bytes = (entries.saturating_mul(256)).max(64 * 1024 * 1024);
    let runtime = RuntimeLimits {
        total_memory_bytes: memory_budget_bytes,
        ..RuntimeLimits::default()
    };

    // Fixture phase: build the journal ahead of the timed phases,
    // and digest its committed events as the oracle's reference.
    let fixture_start = Instant::now();
    let journal = build_replay_journal("bench-replay-long", entries)?;
    let fixture_us = fixture_start.elapsed().as_micros();
    let mut fixture_digest = SUSTAINED_HASH_SEED;
    for seq in 1..=entries {
        fixture_digest = sustained_stream_hash(fixture_digest, &input_event(seq, "replay me"));
    }

    // Tail-length sweep: restore cost against the committed tail
    // behind a (virtual) checkpoint position.
    let mut tails: Vec<u64> = vec![entries / 100, entries / 10];
    tails.retain(|tail| *tail > 0 && *tail < entries);
    tails.sort_unstable();
    tails.dedup();
    for tail in tails {
        let prefix: Vec<JournalEntry> = journal.iter().take(2 + tail as usize).cloned().collect();
        let restore_start = Instant::now();
        let restored = WorldCore::restore_with_runtime(
            "bench-replay-long",
            WorldLimits::default(),
            runtime,
            prefix,
        )
        .map_err(|e| anyhow::anyhow!("restore at tail {tail}: {e:#}"))?;
        let restore_us = restore_start.elapsed().as_micros();
        ensure!(
            restored.replay.len() as u64 == tail,
            "journal_replay_long: tail {tail} restored {} replay events",
            restored.replay.len()
        );
        println!(
            "profile journal_replay_long tail_entries={} entries={} restore_us={} restore_us_per_entry={:.3} memory_budget_bytes={}",
            tail,
            entries,
            restore_us,
            restore_us as f64 / tail as f64,
            memory_budget_bytes,
        );
    }

    // Restore phase at full history (journal cloned ahead of the
    // timer, so the clone is not attributed to restore).
    let timed_journal = journal.clone();
    let restore_start = Instant::now();
    let restored = WorldCore::restore_with_runtime(
        "bench-replay-long",
        WorldLimits::default(),
        runtime,
        timed_journal,
    )
    .map_err(|e| anyhow::anyhow!("restore: {e:#}"))?;
    let restore_us = restore_start.elapsed().as_micros();

    // Replay phase: the guest pass over the restored events, with
    // the digest oracle.
    let replay_start = Instant::now();
    let mut guest = CountingProgram::default();
    let mut replay_digest = SUSTAINED_HASH_SEED;
    for event in &restored.replay {
        guest.update(event)?;
        replay_digest = sustained_stream_hash(replay_digest, event);
    }
    let replay_us = replay_start.elapsed().as_micros();

    let hash_equal = replay_digest == fixture_digest;
    println!(
        "profile journal_replay_long entries={} fixture_us={} restore_us={} replay_us={} restore_us_per_entry={:.3} replay_us_per_entry={:.3} seen={} requested={} attained={} hash_equal={} memory_budget_bytes={}",
        entries,
        fixture_us,
        restore_us,
        replay_us,
        restore_us as f64 / entries as f64,
        replay_us as f64 / entries as f64,
        guest.seen,
        entries,
        restored.replay.len(),
        hash_equal,
        memory_budget_bytes,
    );
    ensure!(
        guest.seen == entries,
        "journal_replay_long: guest replay saw {} of {} committed events",
        guest.seen,
        entries
    );
    ensure!(
        hash_equal,
        "journal_replay_long: restored replay digest diverged from the fixture digest"
    );
    Ok(())
}

pub fn bench_guest_replay(events: u64, reps: usize) -> Result<Vec<f64>> {
    let mut target = ReplayTarget { events };
    let mut samples = Vec::new();
    for _ in 0..reps {
        let summary = loadgen::run(
            &mut target,
            &loadgen::RunSpec {
                seed: BENCH_SEED,
                workload: loadgen::Workload {
                    name: "guest_replay".to_owned(),
                    mix: loadgen::MixTable::single(loadgen::OpKind::JournalRead),
                    ops_per_actor: 1,
                    warm_up_ops: 0,
                    payload_bytes: 0,
                },
                profile: loadgen::Profile::honest("bench"),
                scale: "S0".to_owned(),
                surface: loadgen::Surface::InProcess,
                actors: 1,
                operator_allows_remote: false,
            },
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        let stats = summary.stats(loadgen::OpKind::JournalRead);
        samples.push(stats.total().as_secs_f64() * 1e6 / events as f64);
    }
    Ok(samples)
}

/// The `session_fanout` workload on the loadgen core: session setup
/// spawns the world and subscribes every client; the measured
/// operation is one chat round delivered to all of them (a sync
/// round).
struct FanoutTarget {
    runtime: tokio::runtime::Runtime,
    clients: usize,
}

struct FanoutSession {
    handle: WorldHandle,
    tokens: Vec<JoinCapability>,
    receivers: Vec<tokio::sync::broadcast::Receiver<WorldEvent>>,
    round: u64,
}

impl loadgen::Target<FanoutSession> for FanoutTarget {
    fn connect(
        &mut self,
        _seed: u64,
        _actor: &loadgen::Actor,
    ) -> Result<FanoutSession, loadgen::OpError> {
        // WorldHandle::spawn starts the world's task on the runtime,
        // so session setup runs inside block_on, as the pre-core
        // bench did for the whole workload.
        let clients = self.clients;
        self.runtime.block_on(async move {
            let mut core = WorldCore::new("bench-fanout", WorldLimits::default())
                .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
            // Rotate across several senders: the per-participant chat
            // rate limit (50 messages / 10 s window) would otherwise
            // refuse the full-size workload (100 rounds from one sender)
            // partway through. Four senders x 25 rounds stay under the
            // burst cap while measuring the same delivery path.
            let mut tokens = Vec::new();
            for sender in ["bench-0", "bench-1", "bench-2", "bench-3"] {
                let (_participant, token) = core
                    .issue_capability(
                        sender,
                        WorldScopes::JOIN.union(WorldScopes::CHAT),
                        CapabilityBounds {
                            expires_at: None,
                            uses: None,
                        },
                    )
                    .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
                tokens.push(token);
            }
            let handle = WorldHandle::spawn(core);
            let receivers: Vec<_> = (0..clients).map(|_| handle.subscribe()).collect();
            Ok(FanoutSession {
                handle,
                tokens,
                receivers,
                round: 0,
            })
        })
    }

    fn execute(
        &mut self,
        session: &mut FanoutSession,
        op: loadgen::OpKind,
        _payload: &[u8],
    ) -> Result<Duration, loadgen::OpError> {
        match op {
            loadgen::OpKind::WorldSync => {
                let round = session.round;
                session.round += 1;
                let start = Instant::now();
                self.runtime.block_on(async {
                    let token = session.tokens[(round as usize) % session.tokens.len()].clone();
                    session
                        .handle
                        .chat(token, format!("fanout {round}"))
                        .await
                        .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
                    for receiver in &mut session.receivers {
                        let event = receiver
                            .recv()
                            .await
                            .map_err(|e| loadgen::OpError::Failed(format!("fanout recv: {e}")))?;
                        black_box(event.sequence);
                    }
                    Ok::<(), loadgen::OpError>(())
                })?;
                Ok(start.elapsed())
            }
            other => Err(loadgen::OpError::Unsupported(other)),
        }
    }

    fn disconnect(&mut self, _session: FanoutSession) -> Result<(), loadgen::OpError> {
        Ok(())
    }
}

pub fn bench_fanout(clients: usize, rounds: u64, reps: usize) -> Result<Vec<f64>> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut target = FanoutTarget { runtime, clients };
    let mut samples = Vec::new();
    for _ in 0..reps {
        let summary = loadgen::run(
            &mut target,
            &loadgen::RunSpec {
                seed: BENCH_SEED,
                workload: loadgen::Workload {
                    name: "session_fanout".to_owned(),
                    mix: loadgen::MixTable::single(loadgen::OpKind::WorldSync),
                    ops_per_actor: rounds,
                    warm_up_ops: 0,
                    payload_bytes: 0,
                },
                profile: loadgen::Profile::honest("bench"),
                scale: "S0".to_owned(),
                surface: loadgen::Surface::InProcess,
                actors: 1,
                operator_allows_remote: false,
            },
        )
        .map_err(|e| anyhow::anyhow!("{e}"))?;
        let stats = summary.stats(loadgen::OpKind::WorldSync);
        samples.push(stats.total().as_secs_f64() * 1e6 / (rounds * clients as u64) as f64);
    }
    Ok(samples)
}

/// Sizes for the `hot_world_sustained` workload (#18847, cliff 1).
/// The full size is one point of the chapter's 64 / 128 / 256 member
/// sweep; the sweep itself is measurement runs of this workload at
/// `ID_BENCH_HWS_MEMBERS` = 64, 128, 256, not separate code.
struct HotWorldSustainedConfig {
    members: usize,
    senders: usize,
    inputs_per_second: usize,
    duration_secs: u64,
    ack_mode: JournalAckMode,
}

impl HotWorldSustainedConfig {
    fn full() -> Self {
        Self {
            members: mw_env("ID_BENCH_HWS_MEMBERS", 64),
            senders: mw_env("ID_BENCH_HWS_SENDERS", 8),
            inputs_per_second: mw_env("ID_BENCH_HWS_INPUTS_PER_SECOND", 20),
            duration_secs: mw_env("ID_BENCH_HWS_DURATION_SECS", 30) as u64,
            ack_mode: hws_journal_ack_mode(),
        }
    }

    fn quick() -> Self {
        Self {
            members: 4,
            senders: 4,
            inputs_per_second: 20,
            duration_secs: 1,
            ack_mode: hws_journal_ack_mode(),
        }
    }

    fn requested_inputs(&self) -> u64 {
        self.inputs_per_second as u64 * self.duration_secs
    }
}

/// FNV-1a over one event, extending a running stream hash. The stream
/// hash is the cliff-1 oracle's per-member state: two members with the
/// same hash received the same events in the same order.
fn sustained_stream_hash(mut hash: u64, event: &WorldEvent) -> u64 {
    fn fnv1a(mut hash: u64, bytes: &[u8]) -> u64 {
        for byte in bytes {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        hash
    }
    hash = fnv1a(hash, &event.sequence.to_le_bytes());
    hash = fnv1a(hash, &event.participant_id.to_le_bytes());
    if let Ok(bytes) = serde_json::to_vec(&event.kind) {
        hash = fnv1a(hash, &bytes);
    }
    hash
}

const SUSTAINED_HASH_SEED: u64 = 0xcbf2_9ce4_8422_2325;

/// The hot world's journal ack mode: `ID_BENCH_HWS_JOURNAL_ACK_MODE`
/// (`batched` default, `sync`, `async`). The chapter's cliff-1 plan
/// measures journal append throughput on the batched path, so the
/// default is batched rather than the production `sync`.
fn hws_journal_ack_mode() -> JournalAckMode {
    match std::env::var("ID_BENCH_HWS_JOURNAL_ACK_MODE") {
        Ok(value) if !value.trim().is_empty() => parse_journal_ack_mode(&value),
        _ => JournalAckMode::Batched,
    }
}

/// What the `hot_world_sustained` target learned from its one session,
/// read back by the bench driver after the run: the world's own
/// journal-append histogram (the batched append path's cost over the
/// sustained stream) and the per-member stream hashes.
struct SustainedOutcome {
    journal_append_latency: id::world::HistogramSnapshot,
    member_hashes: Vec<u64>,
    acked_hash: u64,
    max_backlog_bytes: u64,
    max_session_backlog_bytes: u64,
    max_session_queue_age_ms: u64,
    delivered_frames: u64,
    refused_frames: u64,
}

/// The `hot_world_sustained` workload on the loadgen core: session
/// setup spawns one world, issues chat capabilities to the rotating
/// senders, and subscribes every member; the measured operation is
/// one sustained input delivered to all members.
struct SustainedTarget {
    runtime: tokio::runtime::Runtime,
    dir: PathBuf,
    ack_mode: JournalAckMode,
    members: usize,
    senders: usize,
    interval: Duration,
    outcome: Option<SustainedOutcome>,
}

struct SustainedSession {
    handle: WorldHandle,
    tokens: Vec<JoinCapability>,
    receivers: Vec<tokio::sync::broadcast::Receiver<WorldEvent>>,
    outbound_metrics: Vec<Arc<SessionQueueMetrics>>,
    member_hashes: Vec<u64>,
    acked_hash: u64,
    input: u64,
    next_slot: Instant,
    max_backlog_bytes: u64,
    max_session_backlog_bytes: u64,
    max_session_queue_age_ms: u64,
}

impl loadgen::Target<SustainedSession> for SustainedTarget {
    fn connect(
        &mut self,
        _seed: u64,
        _actor: &loadgen::Actor,
    ) -> Result<SustainedSession, loadgen::OpError> {
        let members = self.members;
        let senders = self.senders;
        let ack_mode = self.ack_mode;
        let path = self.dir.join("hot-world-sustained.jsonl");
        let _ = std::fs::remove_file(&path);
        self.runtime.block_on(async move {
            // A journaled world (#18847 cliff 1): every chat input is
            // appended through the world's own journal in the selected
            // ack mode before it is acknowledged, so the profile line's
            // journal-append histogram measures the real append path
            // rather than an unjournaled in-memory world.
            let (journal, recovered) =
                FileJournal::open_with_ack_mode(&path, "bench-hot-world", ack_mode)
                    .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
            // A fresh journal holds only its `Created` header.
            if !recovered
                .iter()
                .all(|entry| matches!(entry, JournalEntry::Created { .. }))
            {
                return Err(loadgen::OpError::Failed(
                    "hot_world_sustained: journal was not fresh".to_owned(),
                ));
            }
            let limits = WorldLimits {
                journal_ack_mode: ack_mode,
                ..WorldLimits::default()
            };
            let core = WorldCore::new("bench-hot-world", limits)
                .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
            let handle = WorldHandle::spawn_durable(
                core,
                Box::<EmptyWorldProgram>::default(),
                Some(Box::new(journal)),
            );
            // Rotate inputs across the senders: the per-participant
            // chat rate limit (50 messages / 10 s window) would
            // otherwise refuse a sustained stream from one sender
            // partway through. The rotation is sized so the default
            // rate keeps every sender under the cap; the sender count
            // is recorded in the profile line. The capabilities are
            // issued through the actor, so they are journaled too.
            let mut tokens = Vec::new();
            for sender in 0..senders {
                let sender_name = format!("bench-hws-{sender}");
                let (_participant, token) = handle
                    .issue_bounded(
                        sender_name,
                        WorldScopes::JOIN.union(WorldScopes::CHAT),
                        CapabilityBounds {
                            expires_at: None,
                            uses: None,
                        },
                    )
                    .await
                    .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
                tokens.push(token);
            }
            let receivers: Vec<_> = (0..members).map(|_| handle.subscribe()).collect();
            Ok(SustainedSession {
                handle,
                tokens,
                member_hashes: vec![SUSTAINED_HASH_SEED; members],
                receivers,
                outbound_metrics: (0..members)
                    .map(|_| Arc::new(SessionQueueMetrics::default()))
                    .collect(),
                acked_hash: SUSTAINED_HASH_SEED,
                input: 0,
                next_slot: Instant::now(),
                max_backlog_bytes: 0,
                max_session_backlog_bytes: 0,
                max_session_queue_age_ms: 0,
            })
        })
    }

    fn execute(
        &mut self,
        session: &mut SustainedSession,
        op: loadgen::OpKind,
        _payload: &[u8],
    ) -> Result<Duration, loadgen::OpError> {
        match op {
            loadgen::OpKind::WorldSync => {
                // Target-side pacing (see the header note): sleep to
                // the next input slot, then measure only the send and
                // its delivery to every member.
                let now = Instant::now();
                if session.next_slot > now {
                    std::thread::sleep(session.next_slot - now);
                }
                let input = session.input;
                session.input += 1;
                let start = Instant::now();
                let result = self.runtime.block_on(async {
                    let token = session.tokens[(input as usize) % session.tokens.len()].clone();
                    let event = session
                        .handle
                        .chat(token, format!("sustained {input}"))
                        .await
                        .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
                    session.acked_hash = sustained_stream_hash(session.acked_hash, &event);
                    let encoded_bytes = serde_json::to_vec(&event)
                        .map_err(|e| loadgen::OpError::Failed(format!("event encode: {e:#}")))?
                        .len();
                    let frame_bytes = u64::try_from(encoded_bytes).unwrap_or(u64::MAX);
                    let tickets = session
                        .outbound_metrics
                        .iter()
                        .map(|metrics| metrics.enqueue(frame_bytes))
                        .collect::<Vec<_>>();
                    session.max_backlog_bytes = session
                        .max_backlog_bytes
                        .max(frame_bytes.saturating_mul(session.outbound_metrics.len() as u64));
                    session.max_session_backlog_bytes =
                        session.max_session_backlog_bytes.max(frame_bytes);
                    for (member, ((receiver, metrics), ticket)) in session
                        .receivers
                        .iter_mut()
                        .zip(session.outbound_metrics.iter())
                        .zip(tickets)
                        .enumerate()
                    {
                        let delivered = receiver.recv().await.map_err(|e| {
                            loadgen::OpError::Failed(format!("sustained recv: {e}"))
                        })?;
                        session.member_hashes[member] =
                            sustained_stream_hash(session.member_hashes[member], &delivered);
                        session.max_session_queue_age_ms = session
                            .max_session_queue_age_ms
                            .max(metrics.snapshot().oldest_queued_age_ms);
                        metrics.deliver(ticket);
                    }
                    Ok::<(), loadgen::OpError>(())
                });
                session.next_slot = (start + self.interval).max(Instant::now());
                result?;
                Ok(start.elapsed())
            }
            other => Err(loadgen::OpError::Unsupported(other)),
        }
    }

    fn disconnect(&mut self, session: SustainedSession) -> Result<(), loadgen::OpError> {
        let metrics = self
            .runtime
            .block_on(async { session.handle.metrics().await })
            .map_err(|e| loadgen::OpError::Failed(format!("{e:#}")))?;
        self.outcome = Some(SustainedOutcome {
            journal_append_latency: metrics.journal_append_latency,
            member_hashes: session.member_hashes,
            acked_hash: session.acked_hash,
            max_backlog_bytes: session.max_backlog_bytes,
            max_session_backlog_bytes: session.max_session_backlog_bytes,
            max_session_queue_age_ms: session.max_session_queue_age_ms,
            delivered_frames: session
                .outbound_metrics
                .iter()
                .map(|metrics| metrics.snapshot().delivered_frames)
                .sum(),
            refused_frames: session
                .outbound_metrics
                .iter()
                .map(|metrics| metrics.snapshot().refused_frames)
                .sum(),
        });
        Ok(())
    }
}

pub fn bench_hot_world_sustained(dir: &Path, quick: bool) -> Result<()> {
    let config = if quick {
        HotWorldSustainedConfig::quick()
    } else {
        HotWorldSustainedConfig::full()
    };
    bench_hot_world_sustained_with_config(dir, config)
}

/// Repeat the same sustained fan-out workload at the design's 32/256/320
/// recipient sizes. Each line names its host class and reports the measured
/// delivery/backlog wall; `--quick` remains a single small smoke run.
pub fn bench_capacity_profile(dir: &Path, quick: bool) -> Result<()> {
    if quick {
        return bench_hot_world_sustained(dir, true);
    }
    for members in [32, 256, 320] {
        let mut config = HotWorldSustainedConfig::full();
        config.members = members;
        bench_hot_world_sustained_with_config(dir, config)?;
    }
    Ok(())
}

fn bench_hot_world_sustained_with_config(
    dir: &Path,
    config: HotWorldSustainedConfig,
) -> Result<()> {
    let requested = config.requested_inputs();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let mut target = SustainedTarget {
        runtime,
        dir: dir.to_path_buf(),
        ack_mode: config.ack_mode,
        members: config.members,
        senders: config.senders,
        interval: Duration::from_secs_f64(1.0 / config.inputs_per_second as f64),
        outcome: None,
    };
    let run_started = Instant::now();
    let summary = loadgen::run(
        &mut target,
        &loadgen::RunSpec {
            seed: BENCH_SEED,
            workload: loadgen::Workload {
                name: "hot_world_sustained".to_owned(),
                mix: loadgen::MixTable::single(loadgen::OpKind::WorldSync),
                ops_per_actor: requested,
                warm_up_ops: 0,
                payload_bytes: 0,
            },
            profile: loadgen::Profile::honest("bench"),
            scale: "S0".to_owned(),
            surface: loadgen::Surface::InProcess,
            actors: 1,
            operator_allows_remote: false,
        },
    )
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    let wall_secs = run_started.elapsed().as_secs_f64();
    let stats = summary.stats(loadgen::OpKind::WorldSync);
    let outcome = target
        .outcome
        .context("hot_world_sustained target produced no outcome")?;
    let hash_equal = outcome
        .member_hashes
        .iter()
        .all(|hash| *hash == outcome.acked_hash);
    let journal = &outcome.journal_append_latency;
    let machine_class =
        std::env::var("ID_BENCH_MACHINE_CLASS").unwrap_or_else(|_| "fleet-laptop".to_owned());
    let expected_deliveries = stats.count.saturating_mul(config.members as u64);
    let capacity_wall = if summary.errors > 0
        || stats.count < requested
        || outcome.refused_frames > 0
        || outcome.delivered_frames != expected_deliveries
        || !hash_equal
    {
        "delivery_or_capacity_error"
    } else {
        "none_observed"
    };
    println!(
        "profile hot_world_sustained host_class={} transport=in_process_broadcast backlog_model=encoded_event_bytes_times_recipients members={} senders={} journal_ack_mode={} inputs={} fanout_p50_us={} fanout_p95_us={} fanout_p99_us={} max_backlog_bytes={} max_session_backlog_bytes={} max_session_queue_age_ms={} delivered_frames={} refused_frames={} capacity_wall={} journal_appends={} journal_append_p50_us={} journal_append_p95_us={} journal_append_p99_us={} appends_per_sec={:.1} requested={} attained={} errors={} hash_equal={}",
        machine_class,
        config.members,
        config.senders,
        journal_ack_mode_name(config.ack_mode),
        stats.count,
        stats.percentile_us(500).unwrap_or(0),
        stats.percentile_us(950).unwrap_or(0),
        stats.percentile_us(990).unwrap_or(0),
        outcome.max_backlog_bytes,
        outcome.max_session_backlog_bytes,
        outcome.max_session_queue_age_ms,
        outcome.delivered_frames,
        outcome.refused_frames,
        capacity_wall,
        journal.count,
        histogram_percentile_field(journal, 0.50),
        histogram_percentile_field(journal, 0.95),
        histogram_percentile_field(journal, 0.99),
        journal.count as f64 / wall_secs,
        requested,
        stats.count,
        summary.errors,
        hash_equal,
    );
    ensure!(
        hash_equal,
        "hot_world_sustained: member event streams diverged from the acknowledged stream"
    );
    Ok(())
}
