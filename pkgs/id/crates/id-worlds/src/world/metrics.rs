//! Host metrics for one world (F11.7 slice 1, issue #553).
//!
//! A [`WorldMetrics`] is created with the world and shared between the
//! actor (command latency, journal append latency, checkpoint duration,
//! queue depth), the journal path, and the session layer (frame bytes).
//! Per-operation counters are atomics or fixed arrays: recording a metric
//! never allocates or locks. A bounded weak registry is touched only when a
//! session opens or a stats snapshot is taken. [`WorldMetrics::snapshot`] is
//! what `id world stats` surfaces; the Prometheus endpoint (slice 2) and
//! tracing spans (slice 3) build on the same registry later.
//!
//! Since #2275 the registry also carries a bounded write-locality table
//! (which regions writes concentrate in) and retains the last few
//! snapshot samples so each snapshot can carry the sustained hotness
//! evaluation from [`super::hotness`].

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use serde::{Deserialize, Serialize};

/// Upper bounds of the latency histogram buckets, in microseconds (#29514).
///
/// Ten bounds per decade (1, 1.2, 1.5, 2, 2.5, 3, 4, 5, 6 and 8 times a
/// power of ten) from 10 us to 10 s, so a reported percentile, which is the
/// upper bound of its bucket, is never more than a third above the observation.
/// The earlier seven bounds (100 us, 500 us, 2 ms, 10 ms, 50 ms, 250 ms and
/// 1 s) are all still bounds. The final bucket is the overflow (`> 10s`).
const BUCKET_BOUNDS_US: [u64; 61] = bucket_bounds();
const BUCKETS: usize = BUCKET_BOUNDS_US.len() + 1;

/// Steps of one decade, in tenths of the decade's base.
const DECADE_STEPS: [u64; 10] = [10, 12, 15, 20, 25, 30, 40, 50, 60, 80];

const fn bucket_bounds() -> [u64; 61] {
    let mut bounds = [0_u64; 61];
    let mut base = 1_u64;
    let mut decade = 0;
    while decade < 6 {
        let mut step = 0;
        while step < DECADE_STEPS.len() {
            bounds[decade * DECADE_STEPS.len() + step] = base * DECADE_STEPS[step];
            step += 1;
        }
        base *= 10;
        decade += 1;
    }
    bounds[60] = 10_000_000;
    bounds
}
const MAX_SESSION_METRIC_SNAPSHOTS: usize = 1024;

fn unix_time_ms() -> u64 {
    u64::try_from(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |duration| duration.as_millis()),
    )
    .unwrap_or(u64::MAX)
}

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
    /// Approximate p50 latency in microseconds. `None` when empty.
    #[must_use]
    pub fn p50_us(&self) -> Option<u64> {
        self.quantile_us(50)
    }

    /// Approximate p95 latency in microseconds: the upper bound of the
    /// first bucket holding the 95th-percentile observation. The
    /// overflow bucket reports `u64::MAX` (past every bound). `None`
    /// when nothing was observed.
    #[must_use]
    pub fn p95_us(&self) -> Option<u64> {
        self.quantile_us(95)
    }

    /// Approximate p99 latency in microseconds. `None` when empty.
    #[must_use]
    pub fn p99_us(&self) -> Option<u64> {
        self.quantile_us(99)
    }

    fn quantile_us(&self, percentile: u64) -> Option<u64> {
        if self.count == 0 {
            return None;
        }
        let target = (u128::from(self.count) * u128::from(percentile) / 100).saturating_add(1);
        let mut cumulative = 0_u128;
        for (index, bucket) in self.buckets.iter().enumerate() {
            cumulative = cumulative.saturating_add(u128::from(*bucket));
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
    /// Actor commands handled since the world opened, excluding scope
    /// preflights. The subsequent operation accounts for the work.
    pub commands_total: u64,
    /// Actor commands refused before any world work: chats a
    /// participant's abuse bucket refused (#20616) and delegations
    /// refused before minting (#20622). Not part of `commands_total` or the command
    /// latency, so a refused flood does not read as world load. Absent
    /// (0) in snapshots from binaries before #20616.
    #[serde(default)]
    pub commands_refused_total: u64,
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
    /// The world's logical memory-budget ledger (#22209).
    #[serde(default)]
    pub memory_budget: MemoryBudgetSnapshot,
    /// Outbound sends currently in flight and their terminal outcomes.
    /// Counts are per world and contain no connection identifiers or payloads.
    #[serde(default)]
    pub outbound: OutboundSnapshot,
    /// Identity-free snapshots for currently connected sessions. Bounded by
    /// `MAX_SESSION_METRIC_SNAPSHOTS`; overflow is reported separately.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outbound_sessions: Vec<OutboundSnapshot>,
    /// Live session metric registries omitted after the bounded snapshot cap.
    #[serde(default)]
    pub outbound_sessions_overflow: u64,
    /// Host-wide aggregate, populated by the hub's metrics endpoint.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_capacity: Option<HostCapacitySnapshot>,
    /// Active host-wide pressure policy, populated by the session stats path.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overload: Option<super::overload::OverloadReport>,
    /// Write locality (#2275): per-region journal write counts.
    pub write_locality: WriteLocalitySnapshot,
    /// Sustained hotness over the retained snapshot window (#2275),
    /// evaluated by [`super::hotness`] at snapshot time.
    pub hotness: super::hotness::HotnessReport,
}

/// Aggregate outbound-send accounting for one world. The live queue is the
/// set of sends currently awaiting the transport; successful send completion
/// is the delivery oracle for the synchronous [`crate::world_session::SessionIo`]
/// contract.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OutboundSnapshot {
    /// Frames accepted for sending, including those still in flight.
    pub queued_frames: u64,
    /// Bytes accepted for sending, including those still in flight.
    pub queued_bytes: u64,
    /// Largest simultaneous in-flight byte count observed.
    pub max_queued_bytes: u64,
    /// Approximate age of the oldest currently in-flight frame, in ms.
    #[serde(default)]
    pub oldest_queued_age_ms: u64,
    /// Frames whose transport send completed successfully.
    pub delivered_frames: u64,
    /// Bytes whose transport send completed successfully.
    pub delivered_bytes: u64,
    /// Frames coalesced before transport delivery.
    pub coalesced_frames: u64,
    /// Frames rejected before transport delivery.
    pub refused_frames: u64,
    /// Approximate p50/p95/p99 send completion latency in microseconds.
    pub send_latency: HistogramSnapshot,
}

/// Per-session, identity-free in-flight send accounting. Each ticket has one
/// terminal outcome and can be completed only once by ownership.
#[derive(Debug, Default)]
pub struct SessionQueueMetrics {
    queued_frames: AtomicU64,
    queued_bytes: AtomicU64,
    max_queued_bytes: AtomicU64,
    oldest_queued_since_ms: AtomicU64,
    delivered_frames: AtomicU64,
    delivered_bytes: AtomicU64,
    coalesced_frames: AtomicU64,
    refused_frames: AtomicU64,
    latency: Histogram,
}

/// An in-flight send, containing only its byte size and enqueue instant.
#[derive(Debug)]
pub struct SendTicket {
    bytes: u64,
    started: std::time::Instant,
}

impl SessionQueueMetrics {
    /// Begin tracking one frame before passing it to a transport.
    pub fn enqueue(&self, bytes: u64) -> SendTicket {
        let queued_before = self.queued_frames.fetch_add(1, Ordering::Relaxed);
        if queued_before == 0 {
            self.oldest_queued_since_ms
                .store(unix_time_ms().max(1), Ordering::Relaxed);
        }
        let current = self
            .queued_bytes
            .fetch_add(bytes, Ordering::Relaxed)
            .saturating_add(bytes);
        self.max_queued_bytes.fetch_max(current, Ordering::Relaxed);
        SendTicket {
            bytes,
            started: std::time::Instant::now(),
        }
    }

    /// Record a successful transport send. A refused send must use
    /// [`Self::refuse`] so it can never be counted as delivered.
    pub fn deliver(&self, ticket: SendTicket) {
        self.release_queue(ticket.bytes);
        self.delivered_frames.fetch_add(1, Ordering::Relaxed);
        self.delivered_bytes
            .fetch_add(ticket.bytes, Ordering::Relaxed);
        self.latency.observe(ticket.started.elapsed());
    }

    /// Record transport refusal or failure, releasing the in-flight bytes.
    pub fn refuse(&self, ticket: SendTicket) {
        self.release_queue(ticket.bytes);
        self.refused_frames.fetch_add(1, Ordering::Relaxed);
        self.latency.observe(ticket.started.elapsed());
    }

    /// Record a replaceable frame removed before it reaches the transport.
    pub fn coalesce(&self, ticket: SendTicket) {
        self.release_queue(ticket.bytes);
        self.coalesced_frames.fetch_add(1, Ordering::Relaxed);
    }

    fn release_queue(&self, bytes: u64) {
        self.queued_bytes.fetch_sub(bytes, Ordering::Relaxed);
        let queued_before = self.queued_frames.fetch_sub(1, Ordering::Relaxed);
        if queued_before == 1 {
            self.oldest_queued_since_ms.store(0, Ordering::Relaxed);
            // A concurrent enqueue can race with the final completion. If it
            // starts after the clear, it installs its own timestamp; if it
            // started before the clear, restore an approximate burst start.
            if self.queued_frames.load(Ordering::Relaxed) > 0 {
                let now = unix_time_ms().max(1);
                let _ = self.oldest_queued_since_ms.compare_exchange(
                    0,
                    now,
                    Ordering::Relaxed,
                    Ordering::Relaxed,
                );
            }
        }
    }

    /// Snapshot this session's bounded counters.
    #[must_use]
    pub fn snapshot(&self) -> OutboundSnapshot {
        let queued_frames = self.queued_frames.load(Ordering::Relaxed);
        let oldest_queued_since_ms = self.oldest_queued_since_ms.load(Ordering::Relaxed);
        OutboundSnapshot {
            queued_frames,
            queued_bytes: self.queued_bytes.load(Ordering::Relaxed),
            max_queued_bytes: self.max_queued_bytes.load(Ordering::Relaxed),
            oldest_queued_age_ms: if queued_frames == 0 || oldest_queued_since_ms == 0 {
                0
            } else {
                unix_time_ms().saturating_sub(oldest_queued_since_ms)
            },
            delivered_frames: self.delivered_frames.load(Ordering::Relaxed),
            delivered_bytes: self.delivered_bytes.load(Ordering::Relaxed),
            coalesced_frames: self.coalesced_frames.load(Ordering::Relaxed),
            refused_frames: self.refused_frames.load(Ordering::Relaxed),
            send_latency: self.latency.snapshot(),
        }
    }
}

/// A world's logical memory-budget ledger at snapshot time (#557, #22209).
///
/// These are deterministic logical charges (serialized lengths plus fixed
/// allowances), not an RSS gauge. All zero in snapshots from binaries
/// before #22209.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MemoryBudgetSnapshot {
    /// The world's effective budget, in logical bytes.
    pub limit_bytes: u64,
    /// Logical bytes charged now.
    pub charged_bytes: u64,
    /// Highest logical charge since the world opened.
    pub high_water_bytes: u64,
    /// Charges the ledger refused since the world opened.
    pub refusals: u64,
}

/// Host-wide totals derived from one consistent set of world snapshots.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HostCapacitySnapshot {
    /// Number of world contributors in the sampled set.
    pub active_worlds: u64,
    /// Durable journal appends across the sampled worlds.
    pub durable_appends_total: u64,
    /// Aggregate append latency distribution, retaining the source bucket bounds.
    pub durable_append_latency: HistogramSnapshot,
    /// Live sessions across the sampled worlds.
    pub sessions: u64,
    /// Delivered frame bytes across the sampled worlds.
    pub delivered_frame_bytes: u64,
    /// Outbound frame counts across the sampled worlds.
    pub outbound: OutboundSnapshot,
    /// Number of live session snapshots included in the aggregate.
    pub outbound_sessions_count: u64,
    /// Sessions omitted at the per-world snapshot bound.
    pub outbound_sessions_overflow: u64,
    /// Largest queued-byte total on one session.
    pub max_session_queued_bytes: u64,
    /// Oldest current queue age across sessions, in milliseconds.
    pub oldest_session_queued_age_ms: u64,
    /// Sum of the sampled worlds' memory budgets, in logical bytes (#22209).
    #[serde(default)]
    pub memory_budget_limit_bytes: u64,
    /// Sum of the sampled worlds' current logical charges (#22209).
    #[serde(default)]
    pub memory_charged_bytes: u64,
    /// Memory-budget refusals across the sampled worlds (#22209).
    #[serde(default)]
    pub memory_budget_refusals: u64,
}

impl HostCapacitySnapshot {
    /// Sum each active world's snapshot once. Callers form the contributor
    /// set from active world services, so reconnects do not add contributors.
    #[must_use]
    pub fn aggregate(worlds: &[MetricsSnapshot]) -> Self {
        let mut host = Self {
            active_worlds: u64::try_from(worlds.len()).unwrap_or(u64::MAX),
            ..Self::default()
        };
        for world in worlds {
            host.memory_budget_limit_bytes = host
                .memory_budget_limit_bytes
                .saturating_add(world.memory_budget.limit_bytes);
            host.memory_charged_bytes = host
                .memory_charged_bytes
                .saturating_add(world.memory_budget.charged_bytes);
            host.memory_budget_refusals = host
                .memory_budget_refusals
                .saturating_add(world.memory_budget.refusals);
            host.durable_appends_total = host
                .durable_appends_total
                .saturating_add(world.journal_appends_total);
            merge_histogram(
                &mut host.durable_append_latency,
                &world.journal_append_latency,
            );
            host.sessions = host.sessions.saturating_add(world.sessions);
            host.delivered_frame_bytes = host
                .delivered_frame_bytes
                .saturating_add(world.frame_bytes_total);
            host.outbound.queued_frames = host
                .outbound
                .queued_frames
                .saturating_add(world.outbound.queued_frames);
            host.outbound.queued_bytes = host
                .outbound
                .queued_bytes
                .saturating_add(world.outbound.queued_bytes);
            host.outbound.max_queued_bytes = host
                .outbound
                .max_queued_bytes
                .max(world.outbound.max_queued_bytes);
            host.outbound.delivered_frames = host
                .outbound
                .delivered_frames
                .saturating_add(world.outbound.delivered_frames);
            host.outbound.delivered_bytes = host
                .outbound
                .delivered_bytes
                .saturating_add(world.outbound.delivered_bytes);
            host.outbound.coalesced_frames = host
                .outbound
                .coalesced_frames
                .saturating_add(world.outbound.coalesced_frames);
            host.outbound.refused_frames = host
                .outbound
                .refused_frames
                .saturating_add(world.outbound.refused_frames);
            merge_histogram(
                &mut host.outbound.send_latency,
                &world.outbound.send_latency,
            );
            host.outbound.oldest_queued_age_ms = host
                .outbound
                .oldest_queued_age_ms
                .max(world.outbound.oldest_queued_age_ms);
            host.outbound_sessions_count = host
                .outbound_sessions_count
                .saturating_add(u64::try_from(world.outbound_sessions.len()).unwrap_or(u64::MAX));
            host.outbound_sessions_overflow = host
                .outbound_sessions_overflow
                .saturating_add(world.outbound_sessions_overflow);
            for session in &world.outbound_sessions {
                host.max_session_queued_bytes =
                    host.max_session_queued_bytes.max(session.max_queued_bytes);
                host.oldest_session_queued_age_ms = host
                    .oldest_session_queued_age_ms
                    .max(session.oldest_queued_age_ms);
            }
        }
        host
    }
}

fn merge_histogram(total: &mut HistogramSnapshot, part: &HistogramSnapshot) {
    if total.bucket_bounds_us.is_empty() {
        total.bucket_bounds_us = part.bucket_bounds_us.clone();
        total.buckets = vec![0; part.buckets.len()];
    }
    if total.bucket_bounds_us != part.bucket_bounds_us || total.buckets.len() != part.buckets.len()
    {
        return;
    }
    total.count = total.count.saturating_add(part.count);
    total.sum_us = total.sum_us.saturating_add(part.sum_us);
    for (bucket, count) in total.buckets.iter_mut().zip(&part.buckets) {
        *bucket = bucket.saturating_add(*count);
    }
}

#[derive(Debug)]
struct Inner {
    commands_total: AtomicU64,
    commands_refused_total: AtomicU64,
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
    outbound: Arc<SessionQueueMetrics>,
    session_outbound: Mutex<Vec<Weak<SessionQueueMetrics>>>,
    session_outbound_overflow: AtomicU64,
    memory_limit_bytes: AtomicU64,
    memory_charged_bytes: AtomicU64,
    memory_high_water_bytes: AtomicU64,
    memory_refusals: AtomicU64,
}

impl Default for Inner {
    fn default() -> Self {
        Self {
            commands_total: AtomicU64::new(0),
            commands_refused_total: AtomicU64::new(0),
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
            outbound: Arc::new(SessionQueueMetrics::default()),
            session_outbound: Mutex::new(Vec::new()),
            session_outbound_overflow: AtomicU64::new(0),
            memory_limit_bytes: AtomicU64::new(0),
            memory_charged_bytes: AtomicU64::new(0),
            memory_high_water_bytes: AtomicU64::new(0),
            memory_refusals: AtomicU64::new(0),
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
    /// Shared world-level outbound aggregate. Session runners keep their own
    /// tracker as well; these counters are the `id world stats` rollup.
    #[must_use]
    pub fn outbound_metrics(&self) -> Arc<SessionQueueMetrics> {
        self.inner.outbound.clone()
    }

    /// Register a connection-local outbound tracker for identity-free stats.
    /// Registration happens once at session open, never on the send hot path.
    pub fn register_session_outbound(&self, metrics: &Arc<SessionQueueMetrics>) {
        let Ok(mut sessions) = self.inner.session_outbound.lock() else {
            self.inner
                .session_outbound_overflow
                .fetch_add(1, Ordering::Relaxed);
            return;
        };
        sessions.retain(|session| session.strong_count() > 0);
        if sessions.len() >= MAX_SESSION_METRIC_SNAPSHOTS {
            self.inner
                .session_outbound_overflow
                .fetch_add(1, Ordering::Relaxed);
            return;
        }
        sessions.push(Arc::downgrade(metrics));
    }

    fn session_outbound_snapshot(&self) -> Vec<OutboundSnapshot> {
        let Ok(mut sessions) = self.inner.session_outbound.lock() else {
            return Vec::new();
        };
        let mut snapshots = Vec::with_capacity(sessions.len());
        sessions.retain(|session| {
            if let Some(session) = session.upgrade() {
                snapshots.push(session.snapshot());
                true
            } else {
                false
            }
        });
        snapshots
    }

    /// Record one handled actor command.
    pub fn record_command(&self, latency: Duration) {
        self.inner.commands_total.fetch_add(1, Ordering::Relaxed);
        self.inner.command_latency.observe(latency);
    }

    /// Record one actor command refused before any world work (#20616,
    /// #20622). It stays out of
    /// `commands_total` and the latency histogram, which feed the
    /// command-rate hotness signal and the host overload controller.
    pub fn record_refused_command(&self) {
        self.inner
            .commands_refused_total
            .fetch_add(1, Ordering::Relaxed);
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

    /// Publish the world's memory-budget ledger for snapshots (#22209).
    /// The ledger lives with the world's core; the actor calls this when
    /// the ledger changes, so a snapshot never has to reach into the core.
    pub fn record_memory_budget(&self, ledger: &MemoryBudgetSnapshot) {
        self.inner
            .memory_limit_bytes
            .store(ledger.limit_bytes, Ordering::Relaxed);
        self.inner
            .memory_charged_bytes
            .store(ledger.charged_bytes, Ordering::Relaxed);
        self.inner
            .memory_high_water_bytes
            .store(ledger.high_water_bytes, Ordering::Relaxed);
        self.inner
            .memory_refusals
            .store(ledger.refusals, Ordering::Relaxed);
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
            commands_refused_total: self.inner.commands_refused_total.load(Ordering::Relaxed),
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
            memory_budget: MemoryBudgetSnapshot {
                limit_bytes: self.inner.memory_limit_bytes.load(Ordering::Relaxed),
                charged_bytes: self.inner.memory_charged_bytes.load(Ordering::Relaxed),
                high_water_bytes: self.inner.memory_high_water_bytes.load(Ordering::Relaxed),
                refusals: self.inner.memory_refusals.load(Ordering::Relaxed),
            },
            outbound: self.inner.outbound.snapshot(),
            outbound_sessions: self.session_outbound_snapshot(),
            outbound_sessions_overflow: self
                .inner
                .session_outbound_overflow
                .load(Ordering::Relaxed),
            host_capacity: None,
            overload: None,
            write_locality: self.write_locality_snapshot(),
            hotness: super::hotness::HotnessReport::default(),
        };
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
        let prev = self.inner.hotness_seq.fetch_add(1, Ordering::Relaxed);
        let seq = prev.saturating_add(1);
        let slot_idx = usize::try_from(prev % HOTNESS_WINDOW as u64).unwrap_or(0);
        if let Some(slot) = self.inner.hotness_window.get(slot_idx) {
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
        }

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
        let bucket_of = |us: u64| {
            BUCKET_BOUNDS_US
                .iter()
                .position(|bound| us <= *bound)
                .unwrap_or(BUCKETS - 1)
        };
        assert_eq!(bucket_of(50), 7, "50us is at most 50us");
        assert_eq!(bucket_of(700), 19, "700us is at most 800us");
        assert_eq!(bucket_of(2_000_000), 53, "2s is at most 2s");
        assert_eq!(snapshot.command_latency.buckets[7], 1);
        assert_eq!(snapshot.command_latency.buckets[19], 1);
        assert_eq!(snapshot.command_latency.buckets[53], 1);
        assert_eq!(snapshot.command_latency.buckets.iter().sum::<u64>(), 3);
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
    fn bucket_bounds_keep_the_old_bounds_and_bound_the_error() {
        assert_eq!(BUCKET_BOUNDS_US[0], 10);
        assert_eq!(BUCKET_BOUNDS_US[BUCKET_BOUNDS_US.len() - 1], 10_000_000);
        assert!(BUCKET_BOUNDS_US.windows(2).all(|pair| pair[0] < pair[1]));
        for old in [100, 500, 2_000, 10_000, 50_000, 250_000, 1_000_000] {
            assert!(BUCKET_BOUNDS_US.contains(&old), "{old}us is still a bound");
        }
        // Each bound is at most a third above the one below it, so the upper
        // bound a percentile reports overstates the observation by at most that.
        assert!(
            BUCKET_BOUNDS_US
                .windows(2)
                .all(|pair| pair[1] * 3 <= pair[0] * 4)
        );
    }

    #[test]
    fn tail_percentiles_resolve_between_the_old_bounds() {
        let metrics = WorldMetrics::default();
        for _ in 0..95 {
            metrics.record_command(Duration::from_micros(900));
        }
        for _ in 0..5 {
            metrics.record_command(Duration::from_micros(3_100));
        }
        let latency = metrics.snapshot(0).command_latency;
        // The old bounds reported 2 ms and 10 ms here, and a 10 ms p95 met
        // the hotness command-latency warning bound.
        assert_eq!(latency.p50_us(), Some(1_000));
        assert_eq!(latency.p95_us(), Some(4_000));
        assert_eq!(latency.p99_us(), Some(4_000));
    }

    #[test]
    fn memory_budget_ledger_reaches_world_and_host_snapshots() {
        let first = WorldMetrics::default();
        assert_eq!(
            first.snapshot(0).memory_budget,
            MemoryBudgetSnapshot::default()
        );
        first.record_memory_budget(&MemoryBudgetSnapshot {
            limit_bytes: 1_000,
            charged_bytes: 400,
            high_water_bytes: 600,
            refusals: 2,
        });
        let second = WorldMetrics::default();
        second.record_memory_budget(&MemoryBudgetSnapshot {
            limit_bytes: 2_000,
            charged_bytes: 100,
            high_water_bytes: 100,
            refusals: 1,
        });
        let first_world = first.snapshot(0);
        assert_eq!(first_world.memory_budget.high_water_bytes, 600);
        let host = HostCapacitySnapshot::aggregate(&[first_world, second.snapshot(0)]);
        assert_eq!(host.memory_budget_limit_bytes, 3_000);
        assert_eq!(host.memory_charged_bytes, 500);
        assert_eq!(host.memory_budget_refusals, 3);

        // Snapshots written before #22209 carry no ledger and still decode.
        let mut json = serde_json::to_value(first.snapshot(0)).unwrap();
        json.as_object_mut().unwrap().remove("memory_budget");
        let old: MetricsSnapshot = serde_json::from_value(json).unwrap();
        assert_eq!(old.memory_budget, MemoryBudgetSnapshot::default());
    }

    #[test]
    fn capacity_metrics_match_deterministic_world_and_session_totals() {
        let first = WorldMetrics::default();
        first.record_journal_append(Duration::from_millis(2));
        first.record_journal_append(Duration::from_millis(4));
        first.add_frame_bytes(9);
        let session = Arc::new(SessionQueueMetrics::default());
        first.register_session_outbound(&session);
        let world_queue = first.outbound_metrics();

        let world_delivered = world_queue.enqueue(11);
        let session_delivered = session.enqueue(11);
        assert_eq!(session.snapshot().queued_bytes, 11);
        assert_eq!(session.snapshot().queued_frames, 1);
        std::thread::sleep(Duration::from_millis(5));
        assert!(session.snapshot().oldest_queued_age_ms >= 1);
        world_queue.deliver(world_delivered);
        session.deliver(session_delivered);

        let world_refused = world_queue.enqueue(13);
        let session_refused = session.enqueue(13);
        world_queue.refuse(world_refused);
        session.refuse(session_refused);

        let world_coalesced = world_queue.enqueue(17);
        let session_coalesced = session.enqueue(17);
        world_queue.coalesce(world_coalesced);
        session.coalesce(session_coalesced);

        let first_world = first.snapshot(2);

        let second = WorldMetrics::default();
        second.record_journal_append(Duration::from_millis(1));
        second.add_frame_bytes(7);
        let second_world = second.snapshot(1);

        let host = HostCapacitySnapshot::aggregate(&[first_world.clone(), second_world]);
        assert_eq!(host.active_worlds, 2);
        assert_eq!(host.durable_appends_total, 3);
        assert_eq!(host.sessions, 3);
        assert_eq!(host.delivered_frame_bytes, 16);
        let outbound = session.snapshot();
        assert_eq!(outbound.queued_frames, 0);
        assert_eq!(outbound.queued_bytes, 0);
        assert_eq!(outbound.max_queued_bytes, 17);
        assert_eq!(outbound.oldest_queued_age_ms, 0);
        assert_eq!(outbound.delivered_frames, 1);
        assert_eq!(outbound.delivered_bytes, 11);
        assert_eq!(outbound.refused_frames, 1);
        assert_eq!(outbound.coalesced_frames, 1);
        assert_eq!(outbound.send_latency.count, 2);
        assert_eq!(outbound.send_latency.p50_us().is_some(), true);
        assert_eq!(outbound.send_latency.p95_us().is_some(), true);
        assert_eq!(outbound.send_latency.p99_us().is_some(), true);
        assert_eq!(
            outbound.delivered_frames, 1,
            "refused frames are never delivered"
        );
        assert_eq!(host.outbound.delivered_frames, 1);
        assert_eq!(host.outbound.refused_frames, 1);
        assert_eq!(host.outbound.coalesced_frames, 1);
        assert_eq!(host.outbound.send_latency.count, 2);
        assert_eq!(host.outbound_sessions_count, 1);
        assert_eq!(host.outbound_sessions_overflow, 0);
        assert_eq!(host.max_session_queued_bytes, 17);
        let first_json = serde_json::to_value(first_world).unwrap();
        let session_json = first_json["outbound_sessions"][0].as_object().unwrap();
        assert!(session_json.contains_key("oldest_queued_age_ms"));
        assert!(!session_json.contains_key("session_id"));
        assert!(!session_json.contains_key("participant_id"));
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
        // Back-to-back request-driven snapshots must not manufacture a
        // critical signal from small queue changes.
        metrics.record_queue_depth(1);
        assert_eq!(metrics.snapshot(0).hotness.band, HotnessBand::Healthy);
        metrics.record_queue_depth(2);
        let snapshot = metrics.snapshot(0);
        assert_eq!(snapshot.hotness.band, HotnessBand::Warning);
        assert_eq!(snapshot.hotness.samples, 3);
        let json = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(json["hotness"]["band"], "warning");
    }

    mod proptests {
        use super::*;
        use proptest::prelude::*;

        proptest! {
            #[test]
            fn histogram_quantiles_are_monotonic_and_overflow_safe(
                buckets in prop::array::uniform8(any::<u64>()),
                count in any::<u64>(),
            ) {
                let snapshot = HistogramSnapshot {
                    count,
                    sum_us: u64::MAX,
                    bucket_bounds_us: BUCKET_BOUNDS_US.to_vec(),
                    buckets: buckets.to_vec(),
                };
                let p50 = snapshot.p50_us();
                let p95 = snapshot.p95_us();
                let p99 = snapshot.p99_us();
                if count == 0 {
                    prop_assert_eq!(p50, None);
                    prop_assert_eq!(p95, None);
                    prop_assert_eq!(p99, None);
                } else {
                    let (p50, p95, p99) = (p50.unwrap(), p95.unwrap(), p99.unwrap());
                    prop_assert!(p50 <= p95);
                    prop_assert!(p95 <= p99);
                }
            }

            #[test]
            fn host_capacity_aggregate_is_commutative_and_saturates_safely(
                entries in prop::collection::vec(
                    (any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>(), any::<u64>()),
                    0..=8,
                ),
            ) {
                let worlds: Vec<MetricsSnapshot> = entries
                    .iter()
                    .map(|&(appends, sessions, bytes, max_q, age)| MetricsSnapshot {
                        journal_appends_total: appends,
                        journal_append_latency: HistogramSnapshot {
                            count: appends,
                            sum_us: bytes,
                            bucket_bounds_us: BUCKET_BOUNDS_US.to_vec(),
                            buckets: vec![appends, 0, 0, 0, 0, 0, 0, 0],
                        },
                        sessions,
                        frame_bytes_total: bytes,
                        outbound: OutboundSnapshot {
                            queued_frames: sessions,
                            queued_bytes: bytes,
                            max_queued_bytes: max_q,
                            oldest_queued_age_ms: age,
                            delivered_frames: appends,
                            delivered_bytes: bytes,
                            coalesced_frames: sessions,
                            refused_frames: appends,
                            send_latency: HistogramSnapshot {
                                count: appends,
                                sum_us: bytes,
                                bucket_bounds_us: BUCKET_BOUNDS_US.to_vec(),
                                buckets: vec![0, appends, 0, 0, 0, 0, 0, 0],
                            },
                        },
                        ..MetricsSnapshot::default()
                    })
                    .collect();

                let forward = HostCapacitySnapshot::aggregate(&worlds);
                let reversed: Vec<MetricsSnapshot> = worlds.iter().cloned().rev().collect();
                let backward = HostCapacitySnapshot::aggregate(&reversed);

                prop_assert_eq!(&forward, &backward);
                prop_assert_eq!(forward.active_worlds, worlds.len() as u64);
                let expected_max_q = worlds
                    .iter()
                    .map(|w| w.outbound.max_queued_bytes)
                    .max()
                    .unwrap_or(0);
                prop_assert_eq!(forward.outbound.max_queued_bytes, expected_max_q);
            }

            #[test]
            fn write_locality_conserves_writes_and_sorts_descending(
                regions in prop::collection::vec("[a-z0-9_-]{1,12}", 0..=48),
            ) {
                let metrics = WorldMetrics::default();
                for region in &regions {
                    metrics.record_write_locality(region);
                }
                let snap = metrics.snapshot(0).write_locality;
                let accounted: u64 = snap.regions.iter().map(|r| r.writes).sum();
                prop_assert_eq!(snap.total_writes, regions.len() as u64);
                prop_assert_eq!(accounted + snap.overflow_writes, snap.total_writes);
                prop_assert!(snap.regions.len() <= WRITE_LOCALITY_SLOTS);
                prop_assert!(snap.regions.windows(2).all(|w| w[0].writes >= w[1].writes));
            }

            #[test]
            fn session_queue_metrics_conserves_frames_and_bytes(
                ops in prop::collection::vec((0u8..4u8, 0u64..=4096u64), 0..=40),
            ) {
                let queue = SessionQueueMetrics::default();
                let mut in_flight: Vec<(SendTicket, u64)> = Vec::new();
                let mut total_enqueued = 0_u64;
                let mut expected_delivered = 0_u64;
                let mut expected_delivered_bytes = 0_u64;
                let mut expected_refused = 0_u64;
                let mut expected_coalesced = 0_u64;

                for (op, bytes) in ops {
                    match op {
                        0 => {
                            let ticket = queue.enqueue(bytes);
                            in_flight.push((ticket, bytes));
                            total_enqueued += 1;
                        }
                        1 => {
                            if let Some((ticket, b)) = in_flight.pop() {
                                queue.deliver(ticket);
                                expected_delivered += 1;
                                expected_delivered_bytes += b;
                            }
                        }
                        2 => {
                            if let Some((ticket, _)) = in_flight.pop() {
                                queue.refuse(ticket);
                                expected_refused += 1;
                            }
                        }
                        _ => {
                            if let Some((ticket, _)) = in_flight.pop() {
                                queue.coalesce(ticket);
                                expected_coalesced += 1;
                            }
                        }
                    }
                }

                let snap = queue.snapshot();
                let expected_queued_bytes: u64 = in_flight.iter().map(|(_, b)| *b).sum();
                prop_assert_eq!(snap.queued_frames, in_flight.len() as u64);
                prop_assert_eq!(snap.queued_bytes, expected_queued_bytes);
                prop_assert!(snap.max_queued_bytes >= snap.queued_bytes);
                prop_assert_eq!(snap.delivered_frames, expected_delivered);
                prop_assert_eq!(snap.delivered_bytes, expected_delivered_bytes);
                prop_assert_eq!(snap.refused_frames, expected_refused);
                prop_assert_eq!(snap.coalesced_frames, expected_coalesced);
                prop_assert_eq!(
                    snap.delivered_frames
                        + snap.refused_frames
                        + snap.coalesced_frames
                        + snap.queued_frames,
                    total_enqueued
                );
            }
        }
    }
}
