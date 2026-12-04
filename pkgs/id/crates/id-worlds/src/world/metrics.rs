//! Host metrics for one world (F11.7 slice 1, issue #553).
//!
//! A [`WorldMetrics`] is created with the world and shared between the
//! actor (command latency, journal append latency, checkpoint duration,
//! queue depth), the journal path, and the session layer (frame bytes).
//! Every field is an atomic or a fixed array of atomics: recording a
//! metric never allocates and never locks, so the hot paths stay cheap.
//! [`WorldMetrics::snapshot`] is what `id world stats` surfaces; the
//! Prometheus endpoint (slice 2) and tracing spans (slice 3) build on the
//! same registry later.
//!
//! Since #2275 the registry also carries a bounded write-locality table
//! (which regions writes concentrate in) and retains the last few
//! snapshot samples so each snapshot can carry the sustained hotness
//! evaluation from [`super::hotness`].

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Upper bounds of the latency histogram buckets, in microseconds. The
/// final bucket is the overflow (`> 1s`).
const BUCKET_BOUNDS_US: [u64; 7] = [100, 500, 2_000, 10_000, 50_000, 250_000, 1_000_000];
const BUCKETS: usize = BUCKET_BOUNDS_US.len() + 1;

/// A fixed-bucket latency histogram: bucket counts, total count, and the
/// sum of observed microseconds (so a mean is always derivable).
#[derive(Debug)]
struct Histogram {
    buckets: [AtomicU64; BUCKETS],
    count: AtomicU64,
    sum_us: AtomicU64,
}

impl Default for Histogram {
    fn default() -> Self {
        Self {
            buckets: std::array::from_fn(|_| AtomicU64::new(0)),
            count: AtomicU64::new(0),
            sum_us: AtomicU64::new(0),
        }
    }
}

impl Histogram {
    fn observe(&self, duration: Duration) {
        let us = u64::try_from(duration.as_micros()).unwrap_or(u64::MAX);
        let bucket = BUCKET_BOUNDS_US
            .iter()
            .position(|bound| us <= *bound)
            .unwrap_or(BUCKETS - 1);
        self.buckets[bucket].fetch_add(1, Ordering::Relaxed);
        self.count.fetch_add(1, Ordering::Relaxed);
        self.sum_us.fetch_add(us, Ordering::Relaxed);
    }

    fn snapshot(&self) -> HistogramSnapshot {
        HistogramSnapshot {
            count: self.count.load(Ordering::Relaxed),
            sum_us: self.sum_us.load(Ordering::Relaxed),
            bucket_bounds_us: BUCKET_BOUNDS_US.to_vec(),
            buckets: self
                .buckets
                .iter()
                .map(|bucket| bucket.load(Ordering::Relaxed))
                .collect(),
        }
    }
}

/// One latency histogram at snapshot time.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistogramSnapshot {
    /// Observations recorded.
    pub count: u64,
    /// Sum of the observed latencies, in microseconds.
    pub sum_us: u64,
    /// Upper bound of each bucket except the last (the overflow bucket).
    pub bucket_bounds_us: Vec<u64>,
    /// Per-bucket observation counts; one longer than `bucket_bounds_us`.
    pub buckets: Vec<u64>,
}

impl HistogramSnapshot {
    /// Approximate p95 latency in microseconds: the upper bound of the
    /// first bucket holding the 95th-percentile observation. The
    /// overflow bucket reports `u64::MAX` (past every bound). `None`
    /// when nothing was observed.
    #[must_use]
    pub fn p95_us(&self) -> Option<u64> {
        if self.count == 0 {
            return None;
        }
        let target = self.count * 95 / 100 + 1;
        let mut cumulative = 0_u64;
        for (index, bucket) in self.buckets.iter().enumerate() {
            cumulative += bucket;
            if cumulative >= target {
                return Some(
                    self.bucket_bounds_us
                        .get(index)
                        .copied()
                        .unwrap_or(u64::MAX),
                );
            }
        }
        Some(u64::MAX)
    }
}

/// Writes recorded for one region (topic) of the world.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegionWrites {
    /// FNV-1a hash of the region name, lowercase hex. The record path
    /// never stores or allocates the name itself; the hash is the
    /// stable identity consumers group by.
    pub region_hash: String,
    /// Journal writes recorded for the region.
    pub writes: u64,
}

/// The write-locality table at snapshot time (#2275): which regions
/// the world's writes concentrate in — the evidence the #2059 rung-1
/// (topic partition) vs rung-2 (region shard) decision reads.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WriteLocalitySnapshot {
    /// Regions with at least one recorded write, most writes first.
    pub regions: Vec<RegionWrites>,
    /// Writes whose region found no free slot (table full).
    pub overflow_writes: u64,
    /// All locality-recorded writes, regions and overflow together.
    pub total_writes: u64,
}

/// Number of region slots in the write-locality table. Bounded by
/// design: recording never allocates, so a world writing to more
/// distinct regions than this counts the rest as overflow.
const WRITE_LOCALITY_SLOTS: usize = 16;

/// One locality slot: the region hash it claimed (0 = unclaimed) and
/// its write count. Claimed with a single CAS on the record path.
#[derive(Debug, Default)]
struct LocalitySlot {
    region_hash: AtomicU64,
    writes: AtomicU64,
}

/// How many snapshot samples the hotness window retains.
const HOTNESS_WINDOW: usize = 8;

/// One retained snapshot sample for the hotness window. Plain atomics,
/// like every other field here: pushing a sample never allocates.
#[derive(Debug, Default)]
struct RetainedSample {
    seq: AtomicU64,
    at_ms: AtomicU64,
    commands_total: AtomicU64,
    queue_depth: AtomicU64,
    command_count: AtomicU64,
    command_p95_us: AtomicU64,
    journal_count: AtomicU64,
    journal_p95_us: AtomicU64,
}

/// FNV-1a hash of a region name; never 0 (0 marks an unclaimed slot).
fn region_hash(name: &str) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in name.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    if hash == 0 { 1 } else { hash }
}

/// All of one world's host metrics at snapshot time — the `metrics`
/// object in `id world stats` output.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MetricsSnapshot {
    /// Actor commands handled since the world opened.
    pub commands_total: u64,
    /// Time spent handling actor commands.
    pub command_latency: HistogramSnapshot,
    /// Journal entries appended (each append fsyncs before returning).
    pub journal_appends_total: u64,
    /// Journal append latency, including the fsync.
    pub journal_append_latency: HistogramSnapshot,
    /// Journal checkpoints (compactions) completed.
    pub checkpoints_total: u64,
    /// Time spent checkpointing the journal.
    pub checkpoint_duration: HistogramSnapshot,
    /// Bytes of session frames sent for this world.
    pub frame_bytes_total: u64,
    /// Commands waiting in the actor's queue at the last dequeue.
    pub actor_queue_depth: u64,
    /// Deepest actor queue depth observed at a dequeue.
    pub actor_queue_depth_max: u64,
    /// Live sessions (joined participants) at snapshot time.
    pub sessions: u64,
    /// Distinct participants holding at least one live session at
    /// snapshot time (one participant may hold several sessions). Absent
    /// (0) in snapshots from binaries before #11775.
    #[serde(default)]
    pub participants: u64,
    /// Write locality (#2275): per-region journal write counts.
    pub write_locality: WriteLocalitySnapshot,
    /// Sustained hotness over the retained snapshot window (#2275),
    /// evaluated by [`super::hotness`] at snapshot time.
    pub hotness: super::hotness::HotnessReport,
    /// Per-session capacity accounting (#19835, C-6305-S1): one entry
    /// per live session registered with this world's capacity registry,
    /// ordered by an opaque session index — never a participant id,
    /// token, or frame content. Absent (empty) in snapshots from
    /// binaries before #19835.
    #[serde(default)]
    pub capacity_sessions: Vec<SessionCapacitySnapshot>,
    /// This world's per-session capacity counters summed over its live
    /// sessions (#19835). Absent (zeroed) in snapshots from binaries
    /// before #19835.
    #[serde(default)]
    pub capacity_totals: SessionCapacityTotals,
}

/// Class of an outbound session frame for capacity accounting
/// (#19835). The class decides what the growth policy may do with a
/// queued frame: only [`OutboundClass::EphemeralSnapshot`] frames (a
/// presence snapshot a newer snapshot supersedes) may ever be counted
/// as coalesced. Authorization and membership transitions
/// ([`OutboundClass::Transition`]) are never coalesced, and durable
/// events ([`OutboundClass::DurableEvent`]) are delivered or refused,
/// never silently merged away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutboundClass {
    /// A presence/state snapshot superseded by a newer snapshot.
    EphemeralSnapshot,
    /// A committed world event; delivery is durable or refused.
    DurableEvent,
    /// An authorization or membership transition.
    Transition,
}

/// One live session's capacity accounting at snapshot time (#19835).
/// Identified only by `session_index`, an opaque ordinal assigned at
/// snapshot time: the snapshot carries no participant id, capability
/// token, or frame content, by construction — the registry never
/// receives any of those.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionCapacitySnapshot {
    /// Opaque ordinal of the session within this snapshot.
    pub session_index: u64,
    /// Frames queued for the session and not yet delivered.
    pub queued_frames: u64,
    /// Bytes of the queued frames.
    pub queued_bytes: u64,
    /// Age of the oldest queued frame at snapshot time, in
    /// milliseconds; `None` when the queue is empty.
    pub oldest_queued_age_ms: Option<u64>,
    /// Frames delivered to the session.
    pub delivered_frames: u64,
    /// Bytes delivered to the session.
    pub delivered_bytes: u64,
    /// Delivery latency (enqueue-to-delivered) histogram.
    pub delivery_latency: HistogramSnapshot,
    /// Queued ephemeral snapshots superseded before delivery.
    pub coalesced_frames: u64,
    /// Coalesce attempts that named a transition frame and were
    /// refused: transitions are never counted as coalesced.
    pub transition_coalesce_skips: u64,
    /// Frames refused for the session (explicit refusal path).
    pub refused_frames: u64,
    /// Refusals because a capacity wall (queue frames/bytes, session
    /// table) was already reached.
    pub overflow_refusals: u64,
}

/// Per-session capacity counters summed over a set of sessions (one
/// world's live sessions, or every world on the host) (#19835).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionCapacityTotals {
    /// Live sessions contributing to these totals.
    pub live_sessions: u64,
    /// Frames queued across all contributing sessions.
    pub queued_frames: u64,
    /// Bytes queued across all contributing sessions.
    pub queued_bytes: u64,
    /// Largest queued-byte backlog of any single session — the
    /// per-session capacity wall the growth policy reads.
    pub max_queued_bytes_per_session: u64,
    /// Oldest queued frame age across all sessions, in milliseconds;
    /// `None` when every queue is empty.
    pub oldest_queued_age_ms: Option<u64>,
    /// Frames delivered across all sessions.
    pub delivered_frames: u64,
    /// Bytes delivered across all sessions.
    pub delivered_bytes: u64,
    /// Coalesced ephemeral snapshots across all sessions.
    pub coalesced_frames: u64,
    /// Refused transition-coalesce attempts across all sessions.
    pub transition_coalesce_skips: u64,
    /// Refused frames across all sessions.
    pub refused_frames: u64,
    /// Capacity-wall refusals across all sessions.
    pub overflow_refusals: u64,
    /// Sessions that could not be registered because the session
    /// table was full.
    pub unregistered_sessions: u64,
}

/// Host-wide capacity aggregates (#19835): the sum of the contributing
/// worlds' snapshots over the same interval. Session counts are live
/// gauges summed at snapshot time, so a session that reconnects (old
/// registration released, new one taken) is counted once, never twice.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCapacitySnapshot {
    /// Worlds contributing to this aggregate.
    pub active_worlds: u64,
    /// Actor commands handled across all worlds.
    pub commands_total: u64,
    /// Durable journal appends across all worlds.
    pub journal_appends_total: u64,
    /// Journal append latency merged across all worlds (identical
    /// bucket bounds, so the merge is exact).
    pub journal_append_latency: HistogramSnapshot,
    /// Journal checkpoints across all worlds.
    pub checkpoints_total: u64,
    /// Session frame bytes sent across all worlds.
    pub frame_bytes_total: u64,
    /// Actor queue depth summed across all worlds.
    pub actor_queue_depth: u64,
    /// Deepest actor queue depth of any single world.
    pub actor_queue_depth_max: u64,
    /// Live sessions across all worlds (gauge sum).
    pub sessions: u64,
    /// Distinct participants across all worlds.
    pub participants: u64,
    /// Per-session capacity totals across all worlds.
    pub capacity_totals: SessionCapacityTotals,
}

fn merge_histogram(into: &mut HistogramSnapshot, from: &HistogramSnapshot) {
    into.count += from.count;
    into.sum_us += from.sum_us;
    if into.bucket_bounds_us.is_empty() {
        into.bucket_bounds_us.clone_from(&from.bucket_bounds_us);
    }
    if into.buckets.len() < from.buckets.len() {
        into.buckets.resize(from.buckets.len(), 0);
    }
    for (slot, add) in into.buckets.iter_mut().zip(from.buckets.iter()) {
        *slot += add;
    }
}

fn merge_capacity_totals(into: &mut SessionCapacityTotals, from: &SessionCapacityTotals) {
    into.live_sessions += from.live_sessions;
    into.queued_frames += from.queued_frames;
    into.queued_bytes += from.queued_bytes;
    into.max_queued_bytes_per_session = into
        .max_queued_bytes_per_session
        .max(from.max_queued_bytes_per_session);
    into.oldest_queued_age_ms = match (into.oldest_queued_age_ms, from.oldest_queued_age_ms) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, other) => other,
    };
    into.delivered_frames += from.delivered_frames;
    into.delivered_bytes += from.delivered_bytes;
    into.coalesced_frames += from.coalesced_frames;
    into.transition_coalesce_skips += from.transition_coalesce_skips;
    into.refused_frames += from.refused_frames;
    into.overflow_refusals += from.overflow_refusals;
    into.unregistered_sessions += from.unregistered_sessions;
}

/// Aggregate per-world snapshots into the host-wide capacity view
/// (#19835). Oracle: every summed field equals the sum of the same
/// field over the contributing worlds; gauges (`sessions`,
/// `participants`, queue depth) are summed at snapshot time, and
/// per-session maxima/ages take the max, never a sum.
#[must_use]
pub fn aggregate_host_capacity(worlds: &[MetricsSnapshot]) -> HostCapacitySnapshot {
    let mut host = HostCapacitySnapshot {
        active_worlds: u64::try_from(worlds.len()).unwrap_or(u64::MAX),
        ..HostCapacitySnapshot::default()
    };
    for world in worlds {
        host.commands_total += world.commands_total;
        host.journal_appends_total += world.journal_appends_total;
        merge_histogram(&mut host.journal_append_latency, &world.journal_append_latency);
        host.checkpoints_total += world.checkpoints_total;
        host.frame_bytes_total += world.frame_bytes_total;
        host.actor_queue_depth += world.actor_queue_depth;
        host.actor_queue_depth_max = host.actor_queue_depth_max.max(world.actor_queue_depth_max);
        host.sessions += world.sessions;
        host.participants += world.participants;
        merge_capacity_totals(&mut host.capacity_totals, &world.capacity_totals);
    }
    host
}

/// Most sessions one world's capacity registry tracks at once. Beyond
/// the wall a registration is refused and counted in
/// [`SessionCapacityTotals::unregistered_sessions`].
pub const MAX_CAPACITY_SESSIONS: usize = 1_024;
/// Most frames queued for one session before further enqueues are
/// refused as overflow.
pub const MAX_QUEUED_FRAMES_PER_SESSION: usize = 4_096;
/// Most bytes queued for one session before further enqueues are
/// refused as overflow (16 MiB).
pub const MAX_QUEUED_BYTES_PER_SESSION: u64 = 16 * 1024 * 1024;

/// One queued outbound frame in the capacity registry. Only its size,
/// enqueue time, and class are kept — never its content.
#[derive(Debug)]
struct QueuedFrame {
    bytes: u64,
    at_ms: u64,
    class: OutboundClass,
}

/// Capacity state for one registered session.
#[derive(Debug, Default)]
struct SessionCapacityState {
    queue: VecDeque<QueuedFrame>,
    queued_bytes: u64,
    delivered_frames: u64,
    delivered_bytes: u64,
    delivery_latency: Histogram,
    coalesced_frames: u64,
    transition_coalesce_skips: u64,
    refused_frames: u64,
    overflow_refusals: u64,
}

/// The per-world session capacity registry (#19835). Keyed by an
/// opaque session key the session layer allocates per connection (its
/// ephemeral session id) — never by participant identity. Behind a
/// mutex because only the session layer records here; the actor and
/// journal hot paths keep their lock-free atomics above.
#[derive(Debug, Default)]
struct CapacityRegistry {
    sessions: HashMap<u64, SessionCapacityState>,
    unregistered_sessions: u64,
}

/// Outcome of a [`SessionCapacityMeter::enqueue`] attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnqueueOutcome {
    /// The frame is queued and accounted.
    Queued,
    /// A capacity wall (queue frames/bytes or the session table) was
    /// reached; the frame was refused and counted as overflow.
    RefusedOverflow,
}

/// Outcome of a [`SessionCapacityMeter::coalesce_superseded`] attempt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CoalesceOutcome {
    /// A queued ephemeral snapshot was superseded and removed.
    Coalesced,
    /// The oldest candidate was a transition, which is never
    /// coalesced; it stays queued and the skip is counted.
    SkippedTransition,
    /// No queued ephemeral snapshot exists to coalesce.
    NothingToCoalesce,
}

/// A handle recording one session's outbound capacity accounting into
/// its world's registry (#19835). Obtained from
/// [`WorldMetrics::session_capacity_meter`]; the session layer calls
/// [`WorldMetrics::release_session_capacity`] when the session ends,
/// so a reconnect registers fresh and is never double-counted.
#[derive(Clone, Debug)]
pub struct SessionCapacityMeter {
    inner: Arc<Inner>,
    key: u64,
}

impl SessionCapacityMeter {
    /// Queue one outbound frame of `bytes` in `class` at `now_ms`
    /// (milliseconds since the Unix epoch). Refused, with the overflow
    /// counters bumped, when a capacity wall is already reached.
    pub fn enqueue(&self, class: OutboundClass, bytes: u64, now_ms: u64) -> EnqueueOutcome {
        let mut registry = self
            .inner
            .capacity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(state) = registry.sessions.get_mut(&self.key) else {
            registry.unregistered_sessions += 1;
            return EnqueueOutcome::RefusedOverflow;
        };
        if state.queue.len() >= MAX_QUEUED_FRAMES_PER_SESSION
            || state.queued_bytes.saturating_add(bytes) > MAX_QUEUED_BYTES_PER_SESSION
        {
            state.refused_frames += 1;
            state.overflow_refusals += 1;
            return EnqueueOutcome::RefusedOverflow;
        }
        state.queue.push_back(QueuedFrame {
            bytes,
            at_ms: now_ms,
            class,
        });
        state.queued_bytes += bytes;
        EnqueueOutcome::Queued
    }

    /// Mark the oldest queued frame delivered after `latency`
    /// (enqueue-to-delivered). Returns its byte size, or `None` when
    /// the queue is empty. A delivered frame is never also counted as
    /// coalesced or refused.
    pub fn deliver_next(&self, latency: Duration) -> Option<u64> {
        let mut registry = self
            .inner
            .capacity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let state = registry.sessions.get_mut(&self.key)?;
        let frame = state.queue.pop_front()?;
        state.queued_bytes = state.queued_bytes.saturating_sub(frame.bytes);
        state.delivered_frames += 1;
        state.delivered_bytes += frame.bytes;
        state.delivery_latency.observe(latency);
        Some(frame.bytes)
    }

    /// Drop the oldest queued frame without counting it delivered
    /// (a send that failed after enqueue, paired with
    /// [`Self::record_refused`]). Returns its byte size.
    pub fn discard_next(&self) -> Option<u64> {
        let mut registry = self
            .inner
            .capacity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let state = registry.sessions.get_mut(&self.key)?;
        let frame = state.queue.pop_front()?;
        state.queued_bytes = state.queued_bytes.saturating_sub(frame.bytes);
        Some(frame.bytes)
    }

    /// Coalesce the oldest queued ephemeral snapshot (superseded by a
    /// newer one). Transitions are never coalesced: if the oldest
    /// non-delivered candidate is a transition the attempt is counted
    /// as a skip and the frame stays queued.
    pub fn coalesce_superseded(&self) -> CoalesceOutcome {
        let mut registry = self
            .inner
            .capacity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(state) = registry.sessions.get_mut(&self.key) else {
            return CoalesceOutcome::NothingToCoalesce;
        };
        if let Some(position) = state
            .queue
            .iter()
            .position(|frame| frame.class == OutboundClass::EphemeralSnapshot)
        {
            // A transition queued ahead of the snapshot is not touched
            // either way; only the snapshot leaves the queue.
            if let Some(frame) = state.queue.remove(position) {
                state.queued_bytes = state.queued_bytes.saturating_sub(frame.bytes);
                state.coalesced_frames += 1;
                return CoalesceOutcome::Coalesced;
            }
        }
        if state
            .queue
            .iter()
            .any(|frame| frame.class == OutboundClass::Transition)
        {
            state.transition_coalesce_skips += 1;
            return CoalesceOutcome::SkippedTransition;
        }
        CoalesceOutcome::NothingToCoalesce
    }

    /// Count `frames` broadcast events dropped for this session by a
    /// lagged receiver and replaced by a fresh snapshot resync — the
    /// session layer's one real coalescing point.
    pub fn record_coalesced_events(&self, frames: u64) {
        let mut registry = self
            .inner
            .capacity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(state) = registry.sessions.get_mut(&self.key) {
            state.coalesced_frames += frames;
        }
    }

    /// Count one frame explicitly refused for this session (for
    /// example an oversized frame on the refusal path).
    pub fn record_refused(&self) {
        let mut registry = self
            .inner
            .capacity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(state) = registry.sessions.get_mut(&self.key) {
            state.refused_frames += 1;
        }
    }
}

fn now_unix_ms() -> u64 {
    u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_millis()),
    )
    .unwrap_or(u64::MAX)
}

#[derive(Debug)]
struct Inner {
    commands_total: AtomicU64,
    command_latency: Histogram,
    journal_appends_total: AtomicU64,
    journal_append_latency: Histogram,
    checkpoints_total: AtomicU64,
    checkpoint_duration: Histogram,
    frame_bytes_total: AtomicU64,
    actor_queue_depth: AtomicU64,
    actor_queue_depth_max: AtomicU64,
    write_locality: [LocalitySlot; WRITE_LOCALITY_SLOTS],
    write_locality_overflow: AtomicU64,
    write_locality_total: AtomicU64,
    hotness_window: [RetainedSample; HOTNESS_WINDOW],
    hotness_seq: AtomicU64,
    capacity: Mutex<CapacityRegistry>,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            commands_total: AtomicU64::new(0),
            command_latency: Histogram::default(),
            journal_appends_total: AtomicU64::new(0),
            journal_append_latency: Histogram::default(),
            checkpoints_total: AtomicU64::new(0),
            checkpoint_duration: Histogram::default(),
            frame_bytes_total: AtomicU64::new(0),
            actor_queue_depth: AtomicU64::new(0),
            actor_queue_depth_max: AtomicU64::new(0),
            write_locality: std::array::from_fn(|_| LocalitySlot::default()),
            write_locality_overflow: AtomicU64::new(0),
            write_locality_total: AtomicU64::new(0),
            hotness_window: std::array::from_fn(|_| RetainedSample::default()),
            hotness_seq: AtomicU64::new(0),
            capacity: Mutex::new(CapacityRegistry::default()),
        }
    }
}

/// The shared metrics registry for one world. Cloning is cheap (an
/// `Arc`); every clone records into the same counters.
#[derive(Clone, Debug, Default)]
pub struct WorldMetrics {
    inner: Arc<Inner>,
}

impl WorldMetrics {
    /// Record one handled actor command.
    pub fn record_command(&self, latency: Duration) {
        self.inner.commands_total.fetch_add(1, Ordering::Relaxed);
        self.inner.command_latency.observe(latency);
    }

    /// Record one journal append (the append includes its fsync).
    pub fn record_journal_append(&self, latency: Duration) {
        self.inner
            .journal_appends_total
            .fetch_add(1, Ordering::Relaxed);
        self.inner.journal_append_latency.observe(latency);
    }

    /// Record one completed journal checkpoint.
    pub fn record_checkpoint(&self, duration: Duration) {
        self.inner.checkpoints_total.fetch_add(1, Ordering::Relaxed);
        self.inner.checkpoint_duration.observe(duration);
    }

    /// Record `bytes` of session frames sent for this world.
    pub fn add_frame_bytes(&self, bytes: u64) {
        self.inner
            .frame_bytes_total
            .fetch_add(bytes, Ordering::Relaxed);
    }

    /// Record the actor queue depth observed at a dequeue.
    pub fn record_queue_depth(&self, depth: u64) {
        self.inner.actor_queue_depth.store(depth, Ordering::Relaxed);
        self.inner
            .actor_queue_depth_max
            .fetch_max(depth, Ordering::Relaxed);
    }

    /// Record one journal write against `region` (a topic or entity
    /// reference — the write's locality). Bounded and lock-free: the
    /// region claims a free slot with one CAS or overflows; recording
    /// never allocates.
    pub fn record_write_locality(&self, region: &str) {
        let hash = region_hash(region);
        self.inner
            .write_locality_total
            .fetch_add(1, Ordering::Relaxed);
        let start = usize::try_from(hash % WRITE_LOCALITY_SLOTS as u64).unwrap_or(0);
        for offset in 0..WRITE_LOCALITY_SLOTS {
            let slot = &self.inner.write_locality[(start + offset) % WRITE_LOCALITY_SLOTS];
            let claimed = slot.region_hash.load(Ordering::Relaxed);
            if claimed == hash {
                slot.writes.fetch_add(1, Ordering::Relaxed);
                return;
            }
            if claimed == 0
                && slot
                    .region_hash
                    .compare_exchange(0, hash, Ordering::Relaxed, Ordering::Relaxed)
                    .is_ok()
            {
                slot.writes.fetch_add(1, Ordering::Relaxed);
                return;
            }
        }
        self.inner
            .write_locality_overflow
            .fetch_add(1, Ordering::Relaxed);
    }

    fn write_locality_snapshot(&self) -> WriteLocalitySnapshot {
        let mut regions: Vec<RegionWrites> = self
            .inner
            .write_locality
            .iter()
            .filter_map(|slot| {
                let hash = slot.region_hash.load(Ordering::Relaxed);
                if hash == 0 {
                    None
                } else {
                    Some(RegionWrites {
                        region_hash: format!("{hash:016x}"),
                        writes: slot.writes.load(Ordering::Relaxed),
                    })
                }
            })
            .collect();
        regions.sort_by_key(|region| std::cmp::Reverse(region.writes));
        WriteLocalitySnapshot {
            regions,
            overflow_writes: self.inner.write_locality_overflow.load(Ordering::Relaxed),
            total_writes: self.inner.write_locality_total.load(Ordering::Relaxed),
        }
    }

    /// Register one session's capacity accounting under the opaque
    /// `session_key` (the session layer's ephemeral session id) and
    /// return its meter (#19835). Registering the same key twice
    /// returns a meter for the same state — a registration is a gauge
    /// entry, not a cumulative count, so it cannot double-count.
    /// Beyond [`MAX_CAPACITY_SESSIONS`] the registration is refused
    /// and counted; the returned meter's enqueues then refuse as
    /// overflow.
    pub fn session_capacity_meter(&self, session_key: u64) -> SessionCapacityMeter {
        let mut registry = self
            .inner
            .capacity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if !registry.sessions.contains_key(&session_key) {
            if registry.sessions.len() >= MAX_CAPACITY_SESSIONS {
                registry.unregistered_sessions += 1;
            } else {
                registry
                    .sessions
                    .insert(session_key, SessionCapacityState::default());
            }
        }
        SessionCapacityMeter {
            inner: Arc::clone(&self.inner),
            key: session_key,
        }
    }

    /// Release one session's capacity registration when the session
    /// ends (#19835). A later re-registration (a reconnect) starts
    /// from zero and replaces — never adds to — the released entry.
    pub fn release_session_capacity(&self, session_key: u64) {
        let mut registry = self
            .inner
            .capacity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        registry.sessions.remove(&session_key);
    }

    /// Per-session capacity snapshots for this world, ordered by an
    /// opaque index assigned here (sorted by registration key, which
    /// is never published).
    fn capacity_sessions_snapshot(&self) -> (Vec<SessionCapacitySnapshot>, SessionCapacityTotals) {
        let now_ms = now_unix_ms();
        let registry = self
            .inner
            .capacity
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut keys: Vec<u64> = registry.sessions.keys().copied().collect();
        keys.sort_unstable();
        let mut totals = SessionCapacityTotals {
            live_sessions: u64::try_from(registry.sessions.len()).unwrap_or(u64::MAX),
            unregistered_sessions: registry.unregistered_sessions,
            ..SessionCapacityTotals::default()
        };
        let mut sessions = Vec::with_capacity(keys.len());
        for (index, key) in keys.iter().enumerate() {
            let Some(state) = registry.sessions.get(key) else {
                continue;
            };
            let oldest_queued_age_ms = state
                .queue
                .front()
                .map(|frame| now_ms.saturating_sub(frame.at_ms));
            let snapshot = SessionCapacitySnapshot {
                session_index: u64::try_from(index).unwrap_or(u64::MAX),
                queued_frames: u64::try_from(state.queue.len()).unwrap_or(u64::MAX),
                queued_bytes: state.queued_bytes,
                oldest_queued_age_ms,
                delivered_frames: state.delivered_frames,
                delivered_bytes: state.delivered_bytes,
                delivery_latency: state.delivery_latency.snapshot(),
                coalesced_frames: state.coalesced_frames,
                transition_coalesce_skips: state.transition_coalesce_skips,
                refused_frames: state.refused_frames,
                overflow_refusals: state.overflow_refusals,
            };
            totals.queued_frames += snapshot.queued_frames;
            totals.queued_bytes += snapshot.queued_bytes;
            totals.max_queued_bytes_per_session = totals
                .max_queued_bytes_per_session
                .max(snapshot.queued_bytes);
            totals.oldest_queued_age_ms = match (totals.oldest_queued_age_ms, oldest_queued_age_ms)
            {
                (Some(a), Some(b)) => Some(a.max(b)),
                (Some(a), None) => Some(a),
                (None, other) => other,
            };
            totals.delivered_frames += snapshot.delivered_frames;
            totals.delivered_bytes += snapshot.delivered_bytes;
            totals.coalesced_frames += snapshot.coalesced_frames;
            totals.transition_coalesce_skips += snapshot.transition_coalesce_skips;
            totals.refused_frames += snapshot.refused_frames;
            totals.overflow_refusals += snapshot.overflow_refusals;
            sessions.push(snapshot);
        }
        (sessions, totals)
    }

    /// Snapshot every counter. `sessions` is the live session count,
    /// which only the actor knows (its presence map), so it is supplied
    /// at snapshot time rather than kept here.
    #[must_use]
    pub fn snapshot(&self, sessions: u64) -> MetricsSnapshot {
        self.snapshot_with_participants(sessions, 0)
    }

    /// [`Self::snapshot`] with the distinct connected-participant count,
    /// which, like `sessions`, only the actor knows.
    #[must_use]
    pub fn snapshot_with_participants(&self, sessions: u64, participants: u64) -> MetricsSnapshot {
        let mut snapshot = MetricsSnapshot {
            commands_total: self.inner.commands_total.load(Ordering::Relaxed),
            command_latency: self.inner.command_latency.snapshot(),
            journal_appends_total: self.inner.journal_appends_total.load(Ordering::Relaxed),
            journal_append_latency: self.inner.journal_append_latency.snapshot(),
            checkpoints_total: self.inner.checkpoints_total.load(Ordering::Relaxed),
            checkpoint_duration: self.inner.checkpoint_duration.snapshot(),
            frame_bytes_total: self.inner.frame_bytes_total.load(Ordering::Relaxed),
            actor_queue_depth: self.inner.actor_queue_depth.load(Ordering::Relaxed),
            actor_queue_depth_max: self.inner.actor_queue_depth_max.load(Ordering::Relaxed),
            sessions,
            participants,
            write_locality: self.write_locality_snapshot(),
            hotness: super::hotness::HotnessReport::default(),
            capacity_sessions: Vec::new(),
            capacity_totals: SessionCapacityTotals::default(),
        };
        let (capacity_sessions, capacity_totals) = self.capacity_sessions_snapshot();
        snapshot.capacity_sessions = capacity_sessions;
        snapshot.capacity_totals = capacity_totals;
        snapshot.hotness = self.retain_and_evaluate(&snapshot);
        snapshot
    }

    /// Push this snapshot's sample into the retained window and
    /// evaluate the window's sustained hotness (#2275). Called by
    /// [`WorldMetrics::snapshot`]; the window is fixed-size atomics,
    /// so retaining never allocates either.
    fn retain_and_evaluate(&self, snapshot: &MetricsSnapshot) -> super::hotness::HotnessReport {
        use super::hotness::HotnessSample;
        let at_ms = u64::try_from(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |duration| duration.as_millis()),
        )
        .unwrap_or(u64::MAX);
        let sample = HotnessSample::from_snapshot(at_ms, snapshot);
        let seq = self.inner.hotness_seq.fetch_add(1, Ordering::Relaxed) + 1;
        let slot = &self.inner.hotness_window[(seq as usize - 1) % HOTNESS_WINDOW];
        slot.at_ms.store(sample.at_ms, Ordering::Relaxed);
        slot.commands_total
            .store(sample.commands_total, Ordering::Relaxed);
        slot.queue_depth
            .store(sample.queue_depth, Ordering::Relaxed);
        slot.command_count
            .store(snapshot.command_latency.count, Ordering::Relaxed);
        slot.command_p95_us
            .store(sample.command_p95_us.unwrap_or(u64::MAX), Ordering::Relaxed);
        slot.journal_count
            .store(snapshot.journal_append_latency.count, Ordering::Relaxed);
        slot.journal_p95_us
            .store(sample.journal_p95_us.unwrap_or(u64::MAX), Ordering::Relaxed);
        // Publish last: readers treat a zero seq as an empty slot.
        slot.seq.store(seq, Ordering::Relaxed);

        let mut retained: Vec<(u64, HotnessSample)> = self
            .inner
            .hotness_window
            .iter()
            .filter_map(|slot| {
                let slot_seq = slot.seq.load(Ordering::Relaxed);
                if slot_seq == 0 {
                    return None;
                }
                let command_count = slot.command_count.load(Ordering::Relaxed);
                let journal_count = slot.journal_count.load(Ordering::Relaxed);
                Some((
                    slot_seq,
                    HotnessSample {
                        at_ms: slot.at_ms.load(Ordering::Relaxed),
                        commands_total: slot.commands_total.load(Ordering::Relaxed),
                        queue_depth: slot.queue_depth.load(Ordering::Relaxed),
                        command_p95_us: (command_count > 0)
                            .then(|| slot.command_p95_us.load(Ordering::Relaxed)),
                        journal_p95_us: (journal_count > 0)
                            .then(|| slot.journal_p95_us.load(Ordering::Relaxed)),
                    },
                ))
            })
            .collect();
        retained.sort_by_key(|(slot_seq, _)| *slot_seq);
        let samples: Vec<HotnessSample> = retained.into_iter().map(|(_, sample)| sample).collect();
        super::hotness::evaluate(&samples, &super::hotness::HotnessThresholds::default())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    use super::*;

    #[test]
    fn histogram_buckets_and_snapshot_shape() {
        let metrics = WorldMetrics::default();
        metrics.record_command(Duration::from_micros(50));
        metrics.record_command(Duration::from_micros(700));
        metrics.record_command(Duration::from_secs(2));
        metrics.record_journal_append(Duration::from_micros(120));
        metrics.record_checkpoint(Duration::from_millis(3));
        metrics.add_frame_bytes(41);
        metrics.add_frame_bytes(1);
        metrics.record_queue_depth(3);
        metrics.record_queue_depth(1);

        let snapshot = metrics.snapshot(2);
        assert_eq!(snapshot.commands_total, 3);
        assert_eq!(snapshot.command_latency.count, 3);
        assert_eq!(snapshot.command_latency.sum_us, 50 + 700 + 2_000_000);
        assert_eq!(snapshot.command_latency.buckets.len(), BUCKETS);
        assert_eq!(snapshot.command_latency.buckets[0], 1, "50us in bucket 0");
        assert_eq!(snapshot.command_latency.buckets[2], 1, "700us in bucket 2");
        assert_eq!(
            snapshot.command_latency.buckets[BUCKETS - 1],
            1,
            "2s in the overflow bucket"
        );
        assert_eq!(snapshot.journal_appends_total, 1);
        assert_eq!(snapshot.journal_append_latency.count, 1);
        assert_eq!(snapshot.checkpoints_total, 1);
        assert_eq!(snapshot.checkpoint_duration.count, 1);
        assert_eq!(snapshot.frame_bytes_total, 42);
        assert_eq!(snapshot.actor_queue_depth, 1);
        assert_eq!(snapshot.actor_queue_depth_max, 3);
        assert_eq!(snapshot.sessions, 2);
        // The snapshot is the `id world stats` payload: it must serialize.
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["commands_total"], 3);
        assert_eq!(json["frame_bytes_total"], 42);
    }

    #[test]
    fn write_locality_counts_regions_and_overflows_when_full() {
        let metrics = WorldMetrics::default();
        for _ in 0..3 {
            metrics.record_write_locality("alpha");
        }
        metrics.record_write_locality("beta");
        let snapshot = metrics.snapshot(0);
        assert_eq!(snapshot.write_locality.total_writes, 4);
        assert_eq!(snapshot.write_locality.overflow_writes, 0);
        assert_eq!(snapshot.write_locality.regions.len(), 2);
        // Most writes first: alpha (3) ahead of beta (1).
        assert_eq!(snapshot.write_locality.regions[0].writes, 3);
        assert_eq!(
            snapshot.write_locality.regions[0].region_hash,
            format!("{:016x}", region_hash("alpha"))
        );
        assert_eq!(snapshot.write_locality.regions[1].writes, 1);
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["write_locality"]["total_writes"], 4);

        // More distinct regions than slots: the table stays bounded
        // and the rest land in overflow.
        let metrics = WorldMetrics::default();
        for index in 0..(WRITE_LOCALITY_SLOTS + 4) {
            metrics.record_write_locality(&format!("region-{index}"));
        }
        let snapshot = metrics.snapshot(0);
        assert_eq!(
            snapshot.write_locality.total_writes,
            (WRITE_LOCALITY_SLOTS + 4) as u64
        );
        assert!(snapshot.write_locality.regions.len() <= WRITE_LOCALITY_SLOTS);
        assert!(snapshot.write_locality.overflow_writes > 0);
    }

    #[test]
    fn snapshot_hotness_uses_the_retained_window() {
        use super::super::hotness::HotnessBand;
        let metrics = WorldMetrics::default();
        // One snapshot is never enough to call a world hot.
        assert_eq!(metrics.snapshot(0).hotness.band, HotnessBand::Healthy);
        // Sustained queue growth across snapshots is critical (#2275):
        // each snapshot retains its sample, so the third sees growth.
        metrics.record_queue_depth(1);
        assert_eq!(metrics.snapshot(0).hotness.band, HotnessBand::Healthy);
        metrics.record_queue_depth(2);
        let snapshot = metrics.snapshot(0);
        assert_eq!(snapshot.hotness.band, HotnessBand::Critical);
        assert_eq!(snapshot.hotness.samples, 3);
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["hotness"]["band"], "critical");
    }

    /// Oracle (#19835): a deterministic sequence of world appends and
    /// session enqueue/deliver/coalesce/refuse events; the snapshot
    /// must match totals counted independently here, and a refused
    /// frame must never appear as delivered.
    #[test]
    fn capacity_metrics_model_fixture_matches_independent_counts() {
        let metrics = WorldMetrics::default();
        metrics.record_journal_append(Duration::from_micros(120));
        metrics.record_journal_append(Duration::from_micros(80));
        let session_a = metrics.session_capacity_meter(11);
        let session_b = metrics.session_capacity_meter(22);
        // Session A: queue 3 frames (100 + 200 + 300 bytes), deliver
        // the oldest, coalesce the ephemeral snapshot, refuse one.
        assert_eq!(
            session_a.enqueue(OutboundClass::DurableEvent, 100, 1_000),
            EnqueueOutcome::Queued
        );
        assert_eq!(
            session_a.enqueue(OutboundClass::EphemeralSnapshot, 200, 1_010),
            EnqueueOutcome::Queued
        );
        assert_eq!(
            session_a.enqueue(OutboundClass::DurableEvent, 300, 1_020),
            EnqueueOutcome::Queued
        );
        assert_eq!(
            session_a.deliver_next(Duration::from_micros(500)),
            Some(100)
        );
        assert_eq!(session_a.coalesce_superseded(), CoalesceOutcome::Coalesced);
        session_a.record_refused();
        // Session B: queue 1 frame, leave it queued.
        assert_eq!(
            session_b.enqueue(OutboundClass::DurableEvent, 50, 1_030),
            EnqueueOutcome::Queued
        );

        let snapshot = metrics.snapshot(2);
        assert_eq!(snapshot.journal_appends_total, 2);
        // Independent totals: A queued = 300 (one durable left),
        // delivered = 100, coalesced = 1, refused = 1; B queued = 50.
        assert_eq!(snapshot.capacity_totals.live_sessions, 2);
        assert_eq!(snapshot.capacity_totals.queued_frames, 2);
        assert_eq!(snapshot.capacity_totals.queued_bytes, 350);
        assert_eq!(snapshot.capacity_totals.max_queued_bytes_per_session, 300);
        assert_eq!(snapshot.capacity_totals.delivered_frames, 1);
        assert_eq!(snapshot.capacity_totals.delivered_bytes, 100);
        assert_eq!(snapshot.capacity_totals.coalesced_frames, 1);
        assert_eq!(snapshot.capacity_totals.refused_frames, 1);
        assert_eq!(snapshot.capacity_sessions.len(), 2);
        let a = &snapshot.capacity_sessions[0];
        assert_eq!(a.queued_bytes, 300);
        assert_eq!(a.delivery_latency.count, 1);
        assert_eq!(a.delivery_latency.sum_us, 500);
        // The refused frame was never delivered: delivering the rest
        // of A's queue yields exactly the one remaining durable frame.
        assert_eq!(session_a.deliver_next(Duration::from_micros(1)), Some(300));
        assert_eq!(session_a.deliver_next(Duration::from_micros(1)), None);
    }

    /// Oracle (#19835): host aggregates equal the sum of their
    /// contributing worlds, and a reconnecting session (release +
    /// re-register under a fresh key) is counted once, not twice.
    #[test]
    fn capacity_metrics_host_aggregate_equals_sum_of_worlds() {
        let world_a = WorldMetrics::default();
        world_a.record_journal_append(Duration::from_micros(100));
        world_a.record_checkpoint(Duration::from_millis(1));
        world_a.add_frame_bytes(10);
        let a1 = world_a.session_capacity_meter(7);
        a1.enqueue(OutboundClass::DurableEvent, 40, 2_000);
        // Reconnect: the old registration is released, a new one taken.
        world_a.release_session_capacity(7);
        let a2 = world_a.session_capacity_meter(8);
        a2.enqueue(OutboundClass::DurableEvent, 60, 2_100);
        a2.deliver_next(Duration::from_micros(250));

        let world_b = WorldMetrics::default();
        world_b.record_journal_append(Duration::from_micros(300));
        world_b.record_journal_append(Duration::from_micros(300));
        world_b.add_frame_bytes(5);
        let b1 = world_b.session_capacity_meter(3);
        b1.enqueue(OutboundClass::EphemeralSnapshot, 25, 2_200);

        let snap_a = world_a.snapshot(1);
        let snap_b = world_b.snapshot(1);
        // The reconnect left exactly one live registration on world A.
        assert_eq!(snap_a.capacity_totals.live_sessions, 1);
        assert_eq!(snap_a.capacity_totals.queued_bytes, 0);
        assert_eq!(snap_a.capacity_totals.delivered_bytes, 60);

        let host = aggregate_host_capacity(&[snap_a, snap_b]);
        assert_eq!(host.active_worlds, 2);
        assert_eq!(host.journal_appends_total, 3);
        assert_eq!(host.journal_append_latency.count, 3);
        assert_eq!(host.journal_append_latency.sum_us, 100 + 300 + 300);
        assert_eq!(host.checkpoints_total, 1);
        assert_eq!(host.frame_bytes_total, 15);
        assert_eq!(host.sessions, 2);
        assert_eq!(host.capacity_totals.live_sessions, 2);
        assert_eq!(host.capacity_totals.queued_bytes, 25);
        assert_eq!(host.capacity_totals.delivered_bytes, 60);
        let json = serde_json::to_value(&host).unwrap();
        assert_eq!(json["active_worlds"], 2);
        assert_eq!(json["capacity_totals"]["live_sessions"], 2);
    }

    /// Oracle (#19835): authorization and membership transitions are
    /// never counted as coalesced snapshots.
    #[test]
    fn capacity_metrics_transitions_are_never_coalesced() {
        let metrics = WorldMetrics::default();
        let session = metrics.session_capacity_meter(5);
        session.enqueue(OutboundClass::Transition, 10, 3_000);
        // Only a transition is queued: the coalesce attempt skips it.
        assert_eq!(
            session.coalesce_superseded(),
            CoalesceOutcome::SkippedTransition
        );
        session.enqueue(OutboundClass::EphemeralSnapshot, 20, 3_010);
        session.enqueue(OutboundClass::Transition, 30, 3_020);
        // The ephemeral snapshot coalesces; both transitions stay.
        assert_eq!(session.coalesce_superseded(), CoalesceOutcome::Coalesced);
        let snapshot = metrics.snapshot(1);
        let session_snapshot = &snapshot.capacity_sessions[0];
        assert_eq!(session_snapshot.coalesced_frames, 1);
        assert_eq!(session_snapshot.transition_coalesce_skips, 1);
        assert_eq!(session_snapshot.queued_frames, 2);
        assert_eq!(session_snapshot.queued_bytes, 40);
    }

    /// Oracle (#19835): past the per-session byte wall an enqueue is
    /// refused as overflow and never queued or delivered.
    #[test]
    fn capacity_metrics_overflow_wall_refuses_without_delivery() {
        let metrics = WorldMetrics::default();
        let session = metrics.session_capacity_meter(9);
        assert_eq!(
            session.enqueue(
                OutboundClass::DurableEvent,
                MAX_QUEUED_BYTES_PER_SESSION + 1,
                4_000
            ),
            EnqueueOutcome::RefusedOverflow
        );
        let snapshot = metrics.snapshot(1);
        let session_snapshot = &snapshot.capacity_sessions[0];
        assert_eq!(session_snapshot.queued_frames, 0);
        assert_eq!(session_snapshot.refused_frames, 1);
        assert_eq!(session_snapshot.overflow_refusals, 1);
        assert_eq!(session_snapshot.delivered_frames, 0);
        assert_eq!(session.deliver_next(Duration::from_micros(1)), None);
    }

    /// Oracle (#19835): serialized capacity stats contain no
    /// participant identity, token, or raw frame content — only the
    /// opaque session index and counters.
    #[test]
    fn capacity_metrics_serialized_stats_carry_no_identity() {
        let metrics = WorldMetrics::default();
        let session = metrics.session_capacity_meter(42);
        session.enqueue(OutboundClass::DurableEvent, 12, 5_000);
        let snapshot = metrics.snapshot(1);
        let json = serde_json::to_value(&snapshot).unwrap();
        let entry = &json["capacity_sessions"][0];
        let keys: Vec<&str> = entry
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert!(keys.contains(&"session_index"));
        for forbidden in ["participant", "participant_id", "token", "capability", "content"] {
            assert!(
                !keys.iter().any(|key| key.contains(forbidden)),
                "capacity snapshot leaks {forbidden}: {keys:?}"
            );
        }
        // The registration key itself is never published.
        assert_eq!(entry["session_index"], 0);
    }
}
