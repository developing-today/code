//! High-end gaming (`rich`) replica tracker integrating `id-sync::rich_profile`
//! and `id-sync::profile_negotiation` (`S3.18`, `#27689`).
//!
//! Lives in its own module so `world_net.rs` retains its prod-line headroom.

use std::collections::{BTreeMap, VecDeque};

use id_sync::profile_negotiation::{SyncState, validate_room_id};
use id_sync::rich_profile::{
    AssetDescriptor, InterpolationCadence, MAX_PREFETCH_CABINETS, MAX_PREFETCH_ROOMS, PrefetchHint,
    RichProfileError, RichReplicaEnvelope,
};
use thiserror::Error;

/// Maximum cached R2/CDN asset descriptors tracked per room replica.
pub const MAX_CACHED_ASSETS: usize = 256;

/// Maximum incremental delta records retained for audit/replay inspection.
pub const MAX_RETAINED_DELTAS: usize = 128;

/// Errors returned by [`RichReplicaTracker`].
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum WorldProfileError {
    /// Underlying `id-sync::rich_profile` validation failure.
    #[error("rich profile error: {0}")]
    Rich(#[from] RichProfileError),
    /// Envelope targeted a different room than this tracker.
    #[error("room mismatch: expected `{expected}`, got `{got}`")]
    RoomMismatch {
        /// Room identifier tracked by this replica.
        expected: String,
        /// Room identifier carried by the incoming envelope.
        got: String,
    },
    /// Invalid room identifier supplied to tracker constructor.
    #[error("invalid room_id: {0}")]
    InvalidRoomId(String),
    /// Epoch regressed relative to the current replica.
    #[error("epoch regression: current {current}, got {got}")]
    EpochRegression {
        /// Current committed epoch.
        current: u64,
        /// Incoming envelope epoch.
        got: u64,
    },
    /// Delta jumped forward to a newer epoch without a baseline snapshot.
    #[error("delta epoch jump: current {current}, got {got}")]
    EpochJump {
        /// Current committed epoch.
        current: u64,
        /// Incoming delta epoch.
        got: u64,
    },
    /// Snapshot or delta sequence regressed or skipped.
    #[error("sequence error: {0}")]
    Sequence(&'static str),
    /// Delta arrived before any baseline snapshot.
    #[error("delta received before initial snapshot")]
    NoSnapshot,
    /// Immutable asset identifier attempted to change digest or downgrade immutability.
    #[error("immutable asset `{0}` conflict")]
    ImmutableAssetConflict(String),
    /// Asset cache is completely full of immutable descriptors and cannot evict.
    #[error("asset cache is full of immutable entries")]
    AssetCacheFull,
}

/// One queued prefetch item with deterministic eviction priority.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrefetchEntry {
    /// Identifier of the room or cabinet.
    pub id: String,
    /// Priority (higher is retained preferentially).
    pub priority: u8,
    /// Monotonic insertion sequence for FIFO tie-breaking.
    pub order: u64,
}

/// Deterministic room replica state tracker for `WireProfile::Rich` clients.
#[derive(Debug, Clone)]
pub struct RichReplicaTracker {
    room_id: String,
    has_snapshot: bool,
    epoch: u64,
    head_seq: u64,
    sync_state: SyncState,
    interpolation: InterpolationCadence,
    entity_count: u32,
    state_blake3: [u8; 32],
    snapshot_bytes: Vec<u8>,
    applied_deltas: VecDeque<(u64, [u8; 32])>,
    prefetch_rooms: Vec<PrefetchEntry>,
    prefetch_cabinets: Vec<PrefetchEntry>,
    next_prefetch_order: u64,
    asset_cache: BTreeMap<String, AssetDescriptor>,
    asset_insert_order: BTreeMap<String, u64>,
    next_asset_order: u64,
}

impl RichReplicaTracker {
    /// Create a fresh tracker for `room_id` awaiting its first snapshot.
    pub fn new(
        room_id: String,
        interpolation: InterpolationCadence,
    ) -> Result<Self, WorldProfileError> {
        validate_room_id(&room_id)
            .map_err(|err| WorldProfileError::InvalidRoomId(err.to_string()))?;
        interpolation.validate()?;
        Ok(Self {
            room_id,
            has_snapshot: false,
            epoch: 0,
            head_seq: 0,
            sync_state: SyncState::Stale,
            interpolation,
            entity_count: 0,
            state_blake3: [0_u8; 32],
            snapshot_bytes: Vec::new(),
            applied_deltas: VecDeque::new(),
            prefetch_rooms: Vec::new(),
            prefetch_cabinets: Vec::new(),
            next_prefetch_order: 0,
            asset_cache: BTreeMap::new(),
            asset_insert_order: BTreeMap::new(),
            next_asset_order: 0,
        })
    }

    /// Tracked room identifier.
    #[must_use]
    pub fn room_id(&self) -> &str {
        &self.room_id
    }

    /// Whether a baseline snapshot has been applied.
    #[must_use]
    pub const fn has_snapshot(&self) -> bool {
        self.has_snapshot
    }

    /// Current epoch.
    #[must_use]
    pub const fn epoch(&self) -> u64 {
        self.epoch
    }

    /// Current durable sequence head.
    #[must_use]
    pub const fn head_seq(&self) -> u64 {
        self.head_seq
    }

    /// Current entity synchronization state (`S3.22`).
    #[must_use]
    pub const fn sync_state(&self) -> SyncState {
        self.sync_state
    }

    /// Active 30–60 Hz interpolation cadence.
    #[must_use]
    pub const fn interpolation(&self) -> InterpolationCadence {
        self.interpolation
    }

    /// Current entity count reported by the latest snapshot/delta.
    #[must_use]
    pub const fn entity_count(&self) -> u32 {
        self.entity_count
    }

    /// Deterministic rolling BLAKE3 digest over the applied snapshot and delta chain.
    #[must_use]
    pub const fn state_blake3(&self) -> [u8; 32] {
        self.state_blake3
    }

    /// Queued adjacent room prefetch entries.
    #[must_use]
    pub fn prefetch_rooms(&self) -> &[PrefetchEntry] {
        &self.prefetch_rooms
    }

    /// Queued adjacent cabinet prefetch entries.
    #[must_use]
    pub fn prefetch_cabinets(&self) -> &[PrefetchEntry] {
        &self.prefetch_cabinets
    }

    /// Validated asset descriptor cache.
    #[must_use]
    pub const fn asset_cache(&self) -> &BTreeMap<String, AssetDescriptor> {
        &self.asset_cache
    }

    /// Apply a validated [`RichReplicaEnvelope`] (snapshot or monotonic delta).
    pub fn apply_replica(&mut self, env: RichReplicaEnvelope) -> Result<(), WorldProfileError> {
        env.validate()?;
        if env.room_id != self.room_id {
            return Err(WorldProfileError::RoomMismatch {
                expected: self.room_id.clone(),
                got: env.room_id,
            });
        }
        let sync_state = env.sync_state_enum().ok_or_else(|| {
            WorldProfileError::Rich(RichProfileError::InvalidReplica(
                "invalid sync_state".to_owned(),
            ))
        })?;
        if self.has_snapshot && env.epoch < self.epoch {
            return Err(WorldProfileError::EpochRegression {
                current: self.epoch,
                got: env.epoch,
            });
        }

        if env.is_snapshot {
            if self.has_snapshot && env.epoch == self.epoch && env.head_seq < self.head_seq {
                return Err(WorldProfileError::Sequence("snapshot head_seq regressed"));
            }
            self.has_snapshot = true;
            self.epoch = env.epoch;
            self.head_seq = env.head_seq;
            self.sync_state = sync_state;
            self.interpolation = env.interpolation;
            self.entity_count = env.entity_count;
            self.state_blake3 = env.payload_blake3;
            self.snapshot_bytes = env.payload;
            self.applied_deltas.clear();
            return Ok(());
        }

        if !self.has_snapshot {
            return Err(WorldProfileError::NoSnapshot);
        }
        if env.epoch > self.epoch {
            return Err(WorldProfileError::EpochJump {
                current: self.epoch,
                got: env.epoch,
            });
        }
        if env.epoch < self.epoch {
            return Err(WorldProfileError::EpochRegression {
                current: self.epoch,
                got: env.epoch,
            });
        }
        if env.head_seq <= env.base_seq {
            return Err(WorldProfileError::Sequence(
                "delta head_seq must advance past base_seq",
            ));
        }
        if env.base_seq != self.head_seq {
            return Err(WorldProfileError::Sequence(
                "delta base_seq is non-contiguous",
            ));
        }
        let mut hasher = blake3::Hasher::new();
        hasher.update(&self.state_blake3);
        hasher.update(&env.payload_blake3);
        self.state_blake3 = *hasher.finalize().as_bytes();
        self.head_seq = env.head_seq;
        self.sync_state = sync_state;
        self.interpolation = env.interpolation;
        self.entity_count = env.entity_count;
        if self.applied_deltas.len() == MAX_RETAINED_DELTAS {
            self.applied_deltas.pop_front();
        }
        self.applied_deltas
            .push_back((env.head_seq, env.payload_blake3));
        Ok(())
    }

    /// Merge a validated [`PrefetchHint`] into bounded room/cabinet queues.
    /// When full, deterministically evicts the lowest-priority then oldest entry.
    pub fn enqueue_prefetch(&mut self, hint: PrefetchHint) -> Result<(), WorldProfileError> {
        hint.validate()?;
        for id in hint.room_ids {
            insert_bounded(
                &mut self.prefetch_rooms,
                id,
                hint.priority,
                &mut self.next_prefetch_order,
                MAX_PREFETCH_ROOMS,
            );
        }
        for id in hint.cabinet_ids {
            insert_bounded(
                &mut self.prefetch_cabinets,
                id,
                hint.priority,
                &mut self.next_prefetch_order,
                MAX_PREFETCH_CABINETS,
            );
        }
        Ok(())
    }

    /// Validate and cache an R2/CDN [`AssetDescriptor`], rejecting immutable digest
    /// changes, immutability downgrades, and eviction of immutable entries at capacity.
    pub fn register_asset(&mut self, asset: AssetDescriptor) -> Result<(), WorldProfileError> {
        asset.validate()?;
        if let Some(existing) = self.asset_cache.get(&asset.asset_id) {
            if (existing.immutable && !asset.immutable)
                || ((existing.immutable || asset.immutable)
                    && existing.blake3_digest != asset.blake3_digest)
            {
                return Err(WorldProfileError::ImmutableAssetConflict(asset.asset_id));
            }
        }
        let is_new = !self.asset_cache.contains_key(&asset.asset_id);
        if is_new && self.asset_cache.len() >= MAX_CACHED_ASSETS {
            let victim = self
                .asset_cache
                .iter()
                .filter(|(_, desc)| !desc.immutable)
                .min_by_key(|(key, _)| self.asset_insert_order.get(*key).copied().unwrap_or(0))
                .map(|(key, _)| key.clone());
            let Some(evict_key) = victim else {
                return Err(WorldProfileError::AssetCacheFull);
            };
            self.asset_cache.remove(&evict_key);
            self.asset_insert_order.remove(&evict_key);
        }
        if is_new {
            let order = self.next_asset_order;
            self.next_asset_order = self.next_asset_order.saturating_add(1);
            self.asset_insert_order
                .insert(asset.asset_id.clone(), order);
        }
        self.asset_cache.insert(asset.asset_id.clone(), asset);
        Ok(())
    }

    /// Whether `elapsed_ms` satisfies one full frame step of the 30–60 Hz target cadence.
    #[must_use]
    pub fn should_interpolate_step(&self, elapsed_ms: f64) -> bool {
        elapsed_ms >= self.interpolation.frame_interval_ms()
    }
}

fn insert_bounded(
    queue: &mut Vec<PrefetchEntry>,
    id: String,
    priority: u8,
    next_order: &mut u64,
    cap: usize,
) {
    let order = *next_order;
    *next_order = next_order.saturating_add(1);
    if let Some(existing) = queue.iter_mut().find(|entry| entry.id == id) {
        if priority > existing.priority {
            existing.priority = priority;
        }
        existing.order = order;
        return;
    }
    if queue.len() >= cap
        && let Some((evict_idx, _)) = queue
            .iter()
            .enumerate()
            .min_by_key(|(_, entry)| (entry.priority, entry.order))
    {
        let victim = &queue[evict_idx];
        if (priority, order) < (victim.priority, victim.order) {
            return;
        }
        queue.remove(evict_idx);
    }
    queue.push(PrefetchEntry {
        id,
        priority,
        order,
    });
}
