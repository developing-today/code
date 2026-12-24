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
    ///
    /// # Errors
    ///
    /// Returns [`WorldProfileError::InvalidRoomId`] if `room_id` is invalid, or
    /// [`WorldProfileError::Rich`] if `interpolation` fails cadence validation.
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
    ///
    /// # Errors
    ///
    /// Returns [`WorldProfileError`] if the envelope fails validation, targets a
    /// different room, regresses or jumps epochs without a snapshot, or breaks
    /// delta sequence contiguity.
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
    ///
    /// # Errors
    ///
    /// Returns [`WorldProfileError::Rich`] if `hint` fails validation.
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
    ///
    /// # Errors
    ///
    /// Returns [`WorldProfileError::Rich`] if `asset` fails validation,
    /// [`WorldProfileError::ImmutableAssetConflict`] on immutable digest/flag
    /// conflicts, or [`WorldProfileError::AssetCacheFull`] when the cache is
    /// full of immutable entries.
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
        && let Some((evict_idx, victim)) = queue
            .iter()
            .enumerate()
            .min_by_key(|(_, entry)| (entry.priority, entry.order))
    {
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use proptest::prelude::*;

    use super::*;

    fn valid_cadence(target_hz: u16) -> InterpolationCadence {
        InterpolationCadence {
            target_hz,
            tick_rate_hz: 60,
            max_extrapolation_ms: 100,
            jitter_buffer_frames: 2,
        }
    }

    fn make_asset(id: String, digest: [u8; 32], immutable: bool) -> AssetDescriptor {
        AssetDescriptor {
            url: format!("https://cdn.example.com/assets/{id}"),
            asset_id: id,
            blake3_digest: digest,
            byte_len: 1024,
            content_type: "application/octet-stream".to_owned(),
            immutable,
        }
    }

    proptest! {
        #[test]
        fn snapshot_and_contiguous_deltas_update_rolling_hash(
            epoch in 1_u64..=100,
            snap_seq in 0_u64..=100,
            steps in prop::collection::vec((1_u64..=10, prop::collection::vec(any::<u8>(), 1..=32)), 1..=12),
            hz in 30_u16..=60,
        ) {
            let cadence = valid_cadence(hz);
            let mut tracker = RichReplicaTracker::new("room-alpha".to_owned(), cadence).unwrap();
            prop_assert!(!tracker.has_snapshot());

            let snap_payload = vec![0xAB; 8];
            let snap = RichReplicaEnvelope::new(
                "room-alpha".to_owned(),
                epoch,
                0,
                snap_seq,
                true,
                SyncState::Synced,
                cadence,
                4,
                snap_payload.clone(),
            )
            .unwrap();
            tracker.apply_replica(snap).unwrap();
            prop_assert!(tracker.has_snapshot());
            prop_assert_eq!(tracker.epoch(), epoch);
            prop_assert_eq!(tracker.head_seq(), snap_seq);

            let mut expected_hash = *blake3::hash(&snap_payload).as_bytes();
            let mut seq = snap_seq;
            for (delta_step, payload) in steps {
                let next_seq = seq + delta_step;
                let payload_hash = *blake3::hash(&payload).as_bytes();
                let env = RichReplicaEnvelope::new(
                    "room-alpha".to_owned(),
                    epoch,
                    seq,
                    next_seq,
                    false,
                    SyncState::Synced,
                    cadence,
                    5,
                    payload,
                )
                .unwrap();
                tracker.apply_replica(env).unwrap();

                let mut hasher = blake3::Hasher::new();
                hasher.update(&expected_hash);
                hasher.update(&payload_hash);
                expected_hash = *hasher.finalize().as_bytes();
                seq = next_seq;
            }
            prop_assert_eq!(tracker.head_seq(), seq);
            prop_assert_eq!(tracker.state_blake3(), expected_hash);
        }

        #[test]
        fn delta_before_snapshot_and_room_mismatch_are_rejected(
            other_room in "room-[a-z]{3,8}",
            epoch in 1_u64..=50,
            payload in prop::collection::vec(any::<u8>(), 1..=16),
        ) {
            prop_assume!(other_room != "room-main");
            let cadence = valid_cadence(60);
            let mut tracker = RichReplicaTracker::new("room-main".to_owned(), cadence).unwrap();

            let delta = RichReplicaEnvelope::new(
                "room-main".to_owned(),
                epoch,
                0,
                1,
                false,
                SyncState::Synced,
                cadence,
                1,
                payload.clone(),
            )
            .unwrap();
            prop_assert_eq!(tracker.apply_replica(delta), Err(WorldProfileError::NoSnapshot));

            let wrong_room = RichReplicaEnvelope::new(
                other_room.clone(),
                epoch,
                0,
                1,
                true,
                SyncState::Synced,
                cadence,
                1,
                payload,
            )
            .unwrap();
            prop_assert_eq!(
                tracker.apply_replica(wrong_room),
                Err(WorldProfileError::RoomMismatch {
                    expected: "room-main".to_owned(),
                    got: other_room,
                })
            );
        }

        #[test]
        fn prefetch_queue_respects_max_bounds_and_keeps_highest_priority(
            items in prop::collection::vec(("[a-z]{1,6}", any::<u8>()), 1..=40),
        ) {
            let cadence = valid_cadence(60);
            let mut tracker = RichReplicaTracker::new("room-pref".to_owned(), cadence).unwrap();
            let mut max_priority = 0_u8;
            for (idx, (prefix, priority)) in items.into_iter().enumerate() {
                max_priority = max_priority.max(priority);
                let hint = PrefetchHint {
                    room_ids: vec![format!("r-{prefix}-{idx}")],
                    cabinet_ids: vec![format!("c-{prefix}-{idx}")],
                    priority,
                };
                tracker.enqueue_prefetch(hint).unwrap();
                prop_assert!(tracker.prefetch_rooms().len() <= MAX_PREFETCH_ROOMS);
                prop_assert!(tracker.prefetch_cabinets().len() <= MAX_PREFETCH_CABINETS);
            }
            prop_assert!(
                tracker
                    .prefetch_rooms()
                    .iter()
                    .any(|entry| entry.priority == max_priority)
            );
        }

        #[test]
        fn immutable_asset_rejects_digest_change_and_downgrade(
            id in "[a-z][a-z0-9_-]{1,12}",
            digest_a in any::<[u8; 32]>(),
            digest_b in any::<[u8; 32]>(),
        ) {
            prop_assume!(digest_a != digest_b);
            let cadence = valid_cadence(60);
            let mut tracker = RichReplicaTracker::new("room-asset".to_owned(), cadence).unwrap();

            tracker
                .register_asset(make_asset(id.clone(), digest_a, true))
                .unwrap();
            // Re-registering identical immutable asset is allowed.
            tracker
                .register_asset(make_asset(id.clone(), digest_a, true))
                .unwrap();
            // Changing digest is rejected.
            prop_assert_eq!(
                tracker.register_asset(make_asset(id.clone(), digest_b, true)),
                Err(WorldProfileError::ImmutableAssetConflict(id.clone()))
            );
            // Downgrading immutability is rejected.
            prop_assert_eq!(
                tracker.register_asset(make_asset(id.clone(), digest_a, false)),
                Err(WorldProfileError::ImmutableAssetConflict(id))
            );
        }

        #[test]
        fn should_interpolate_step_matches_cadence_interval(
            hz in 30_u16..=60,
            elapsed_ms in 0.0_f64..=100.0_f64,
        ) {
            let cadence = valid_cadence(hz);
            let tracker = RichReplicaTracker::new("room-hz".to_owned(), cadence).unwrap();
            prop_assert_eq!(
                tracker.should_interpolate_step(elapsed_ms),
                elapsed_ms >= cadence.frame_interval_ms()
            );
        }
    }
}
