//! Pass 4 Lifecycle-GC-Lease bridge connecting [`GamePersistenceStore`],
//! [`BlobObjectStore`], [`PartitionGcBarrier`], and `id_core::jini_lease`.
//!
//! Enforces strict separation between **liveness** (`WorldSession` / `WriteEpoch`)
//! and **durability** (non-expiring local ownership for `AutoSaved` and
//! `PinnedPermanent`), guarantees `PinnedPermanent` GC immunity, resurrects
//! tombstoned blobs on monotonic promotion, and requires audited operator
//! transitions for any demotion.

use std::collections::BTreeMap;
use std::fmt;

use ed25519_dalek::SigningKey;
use id_core::content_id::raw_content_id;
use id_core::game_persistence::{
    GamePersistenceError, InstancePersistencePolicy, PolicyTransitionRecord, ReplayFrame,
    ReplayHeader, ReplaySegmentSummary,
};
use id_core::graph::blob_object::{
    BlobEncryptionProfile, BlobLineageEdge, BlobLineageKind, BlobObjectError, BlobObjectV1,
    BlobResidencyScope, LogicalBlobId,
};
use id_core::id_shape::ContentId;
use id_core::jini_lease::{LeaseDomain, LeaseError, LeaseFence, LocalLeaseWindow};
use id_core::signed_envelope::{EnvelopeId, LogicalGraphId};
use thiserror::Error;

use crate::blob_object_store::{BlobObjectStore, BlobObjectStoreError};
use crate::graph_gc::{
    BlobGcBarrierError, BlobGcError, BlobGcSweepReport, BlobObjectId, PartitionGcBarrier,
    PeerReplicaId,
};

use super::store::{
    AutoSaveWriteOutcome, GamePersistenceStore, GamePersistenceStoreError, InstanceRecord,
};

/// Logical category of one content-addressed blob owned by a game/utility instance.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TrackedBlobKind {
    /// Auto-save checkpoint at sequence `seq`.
    Autosave {
        /// Checkpoint sequence number.
        seq: u64,
        /// Whether this checkpoint is a milestone exempt from rolling pruning.
        milestone: bool,
    },
    /// Replay keyframe state blob at frame `seq`.
    ReplayKeyframe {
        /// Frame sequence number.
        seq: u64,
    },
    /// Replay segment audit blob at `segment_seq`.
    ReplayAudit {
        /// Segment sequence number.
        segment_seq: u64,
    },
}

/// Tracking metadata linking a [`GamePersistenceStore`] payload to its signed
/// `id.blob/v1` envelope in [`BlobObjectStore`] and its holds in [`PartitionGcBarrier`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrackedInstanceBlob {
    /// `id.blob/v1` envelope ID in [`BlobObjectStore`].
    pub envelope_id: EnvelopeId,
    /// `PartitionGcBarrier` blob identifier.
    pub blob_id: BlobObjectId,
    /// `raw-blake3-256` content address of the payload bytes.
    pub content_id: ContentId,
    /// Logical category of this blob.
    pub kind: TrackedBlobKind,
    /// Active barrier live-reference label, if held.
    pub live_ref_label: Option<String>,
    /// Active barrier explicit-pin label, if held.
    pub explicit_pin_label: Option<String>,
    /// Active storage-layer `BlobObjectStore::pin_content` label, if held.
    pub storage_pin_label: Option<String>,
    /// True once this checkpoint blob was retired by rolling retention pruning
    /// (and removed from `GP_AUTOSAVES`), so later policy promotion will not resurrect it.
    pub retired_by_retention: bool,
}

/// Errors returned by [`InstanceLifecycleCoordinator`].
#[derive(Debug, Error)]
pub enum CoordinatorError {
    /// Underlying [`GamePersistenceStore`] error.
    #[error("persistence store error: {0}")]
    Store(#[from] GamePersistenceStoreError),
    /// Underlying [`BlobObjectStore`] error.
    #[error("blob object store error: {0}")]
    BlobStore(#[from] BlobObjectStoreError),
    /// Core persistence policy or contract error.
    #[error("persistence contract error: {0}")]
    Contract(#[from] GamePersistenceError),
    /// Signed `id.blob/v1` envelope error.
    #[error("blob envelope error: {0}")]
    BlobObject(#[from] BlobObjectError),
    /// Pass 4 GC barrier error.
    #[error("GC barrier error: {0}")]
    Barrier(#[from] BlobGcBarrierError),
    /// Pass 4 GC sweep execution error.
    #[error("GC sweep error: {0}")]
    GcSweep(#[from] BlobGcError<BlobObjectStoreError>),
    /// Pass 4 Jini lease or fence error.
    #[error("lease error: {0}")]
    Lease(#[from] LeaseError),
    /// Attempted to expire an instance whose policy is not `Ephemeral`, or whose
    /// ephemeral session lease has not yet expired when `force_close == false`.
    #[error("instance `{instance_id}` cannot be expired: {detail}")]
    CannotExpireInstance {
        /// Instance identifier.
        instance_id: String,
        /// Reason expiration was refused.
        detail: String,
    },
}

/// Pass 4 Lifecycle-GC-Lease coordinator binding [`GamePersistenceStore`],
/// [`BlobObjectStore`], [`PartitionGcBarrier`], and `jini_lease` windows/fences.
pub struct InstanceLifecycleCoordinator {
    store: GamePersistenceStore,
    blob_store: BlobObjectStore,
    barrier: PartitionGcBarrier,
    signer: SigningKey,
    signer_id: String,
    graph_id: LogicalGraphId,
    instance_blobs: BTreeMap<String, Vec<TrackedInstanceBlob>>,
    ephemeral_windows: BTreeMap<String, LocalLeaseWindow>,
    write_fences: BTreeMap<String, LeaseFence>,
    last_autosave_envelope: BTreeMap<String, EnvelopeId>,
}

impl fmt::Debug for InstanceLifecycleCoordinator {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("InstanceLifecycleCoordinator")
            .field("store", &self.store)
            .field("blob_store", &self.blob_store)
            .field("barrier_epoch", &self.barrier.barrier_epoch())
            .field("tracked_instances", &self.instance_blobs.len())
            .finish_non_exhaustive()
    }
}

impl InstanceLifecycleCoordinator {
    /// Construct a new coordinator over `store`, `blob_store`, and `barrier`.
    #[must_use]
    pub fn new(
        store: GamePersistenceStore,
        blob_store: BlobObjectStore,
        barrier: PartitionGcBarrier,
        signer: SigningKey,
        signer_id: impl Into<String>,
        graph_id: LogicalGraphId,
    ) -> Self {
        Self {
            store,
            blob_store,
            barrier,
            signer,
            signer_id: signer_id.into(),
            graph_id,
            instance_blobs: BTreeMap::new(),
            ephemeral_windows: BTreeMap::new(),
            write_fences: BTreeMap::new(),
            last_autosave_envelope: BTreeMap::new(),
        }
    }

    /// Borrow the underlying [`GamePersistenceStore`].
    #[must_use]
    pub const fn store(&self) -> &GamePersistenceStore {
        &self.store
    }

    /// Borrow the underlying [`BlobObjectStore`].
    #[must_use]
    pub const fn blob_store(&self) -> &BlobObjectStore {
        &self.blob_store
    }

    /// Borrow the active [`PartitionGcBarrier`].
    #[must_use]
    pub const fn barrier(&self) -> &PartitionGcBarrier {
        &self.barrier
    }

    /// Mutably borrow the active [`PartitionGcBarrier`] (e.g. for peer frontier acks).
    pub const fn barrier_mut(&mut self) -> &mut PartitionGcBarrier {
        &mut self.barrier
    }

    /// Record a monotonic peer replica frontier acknowledgement on the barrier.
    pub fn record_peer_frontier_ack(
        &mut self,
        peer: &PeerReplicaId,
        acked_epoch: u64,
    ) -> Result<(), CoordinatorError> {
        self.barrier.record_peer_frontier_ack(peer, acked_epoch)?;
        Ok(())
    }

    /// Return all tracked blobs for `instance_id`.
    #[must_use]
    pub fn tracked_blobs(&self, instance_id: &str) -> &[TrackedInstanceBlob] {
        self.instance_blobs
            .get(instance_id)
            .map_or(&[], Vec::as_slice)
    }

    /// Return the active ephemeral [`LocalLeaseWindow`] for `instance_id`, if any.
    #[must_use]
    pub fn ephemeral_window(&self, instance_id: &str) -> Option<LocalLeaseWindow> {
        self.ephemeral_windows.get(instance_id).copied()
    }

    /// Return the active `WriteEpoch` [`LeaseFence`] for `instance_id`, if any.
    #[must_use]
    pub fn write_fence(&self, instance_id: &str) -> Option<&LeaseFence> {
        self.write_fences.get(instance_id)
    }

    /// Register a new instance and initialize its policy-appropriate lease
    /// window (`WorldSession` for `Ephemeral`) or non-expiring durability
    /// guard + `WriteEpoch` fence (`AutoSaved` / `PinnedPermanent`).
    pub fn register_instance(
        &mut self,
        instance_id: impl Into<String>,
        app_id: impl Into<String>,
        world_id: impl Into<String>,
        policy: InstancePersistencePolicy,
        write_lease_epoch: u64,
        now_mono_ms: u64,
    ) -> Result<InstanceRecord, CoordinatorError> {
        let instance_id = instance_id.into();
        policy.validate()?;

        // Explicitly enforce Pass 4 liveness vs durability separation.
        match &policy {
            InstancePersistencePolicy::Ephemeral {
                session_lease_ttl_ms,
                ..
            } => {
                debug_assert_eq!(
                    policy.require_durability_lease_domain(),
                    Ok(LeaseDomain::WorldSession)
                );
                let window = LocalLeaseWindow::new(now_mono_ms, *session_lease_ttl_ms)?;
                let record = self.store.create_instance(
                    instance_id.clone(),
                    app_id,
                    world_id,
                    policy,
                    write_lease_epoch,
                    now_mono_ms,
                )?;
                self.ephemeral_windows.insert(instance_id.clone(), window);
                self.write_fences
                    .insert(instance_id, LeaseFence::new(write_lease_epoch));
                Ok(record)
            }
            InstancePersistencePolicy::AutoSaved { .. }
            | InstancePersistencePolicy::PinnedPermanent { .. } => {
                // Hard Local-First Non-Expiring Ownership Invariant:
                // AutoSaved and PinnedPermanent MUST NOT bind durability to an expiring lease!
                if policy.require_durability_lease_domain().is_ok() {
                    return Err(GamePersistenceError::LocalOwnershipCannotExpire {
                        policy: policy.kind_str(),
                    }
                    .into());
                }
                let record = self.store.create_instance(
                    instance_id.clone(),
                    app_id,
                    world_id,
                    policy,
                    write_lease_epoch,
                    now_mono_ms,
                )?;
                self.write_fences
                    .insert(instance_id, LeaseFence::new(write_lease_epoch));
                Ok(record)
            }
        }
    }

    /// Renew an active `Ephemeral` instance's `WorldSession` lease window using
    /// caller-supplied `now_mono_ms` and relative `ttl_ms`.
    pub fn renew_ephemeral_lease(
        &mut self,
        instance_id: &str,
        ttl_ms: u64,
        now_mono_ms: u64,
    ) -> Result<LocalLeaseWindow, CoordinatorError> {
        let inst = self
            .store
            .get_instance(instance_id)?
            .ok_or_else(|| GamePersistenceStoreError::InstanceNotFound(instance_id.to_owned()))?;
        if !matches!(inst.policy, InstancePersistencePolicy::Ephemeral { .. }) {
            return Err(GamePersistenceError::LocalOwnershipCannotExpire {
                policy: inst.policy.kind_str(),
            }
            .into());
        }
        let next = LocalLeaseWindow::new(now_mono_ms, ttl_ms)?;
        self.ephemeral_windows.insert(instance_id.to_owned(), next);
        Ok(next)
    }

    /// Persist an epoch-fenced auto-save checkpoint in both [`GamePersistenceStore`]
    /// and [`BlobObjectStore`] (linking `id/succeeds` lineage edges), updating
    /// [`PartitionGcBarrier`] pins and tombstoning superseded checkpoints beyond
    /// `keep_latest_checkpoints` for `AutoSaved` instances.
    pub fn record_autosave(
        &mut self,
        instance_id: &str,
        tick: u64,
        schema_version: u32,
        write_lease_epoch: u64,
        payload: &[u8],
        milestone: bool,
        now_mono_ms: u64,
        expected_seq: Option<u64>,
        retraction_epoch: u64,
    ) -> Result<AutoSaveWriteOutcome, CoordinatorError> {
        let inst = self
            .store
            .get_instance(instance_id)?
            .ok_or_else(|| GamePersistenceStoreError::InstanceNotFound(instance_id.to_owned()))?;

        if let Some(fence) = self.write_fences.get(instance_id) {
            fence.check_epoch(write_lease_epoch)?;
        }

        let outcome = self.store.put_autosave(
            instance_id,
            tick,
            schema_version,
            write_lease_epoch,
            payload,
            milestone,
            now_mono_ms,
            expected_seq,
        )?;

        // Advance local LeaseFence after atomic commit succeeds.
        self.write_fences
            .insert(instance_id.to_owned(), LeaseFence::new(write_lease_epoch));

        // Persist content-addressed `id.blob/v1` envelope into BlobObjectStore
        // and link `id/succeeds` from prior checkpoint envelope.
        let prev_env = self.last_autosave_envelope.get(instance_id).copied();
        let tracked = self.persist_blob_and_pin(
            instance_id,
            &inst.policy,
            TrackedBlobKind::Autosave {
                seq: outcome.checkpoint.seq,
                milestone,
            },
            payload,
            prev_env,
        )?;
        self.last_autosave_envelope
            .insert(instance_id.to_owned(), tracked.envelope_id);

        // Tombstone any checkpoints pruned by AutoSaved rolling retention.
        for pruned in &outcome.pruned_checkpoints {
            self.tombstone_autosave_seq(instance_id, pruned.seq, now_mono_ms, retraction_epoch)?;
        }

        Ok(outcome)
    }

    /// Initialize a replay tape for `instance_id`.
    pub fn init_replay(
        &mut self,
        header: &ReplayHeader,
        initial_state_bytes: Option<&[u8]>,
    ) -> Result<(), CoordinatorError> {
        self.store.init_replay(header, initial_state_bytes)?;
        Ok(())
    }

    /// Append a deterministic replay frame and, if `keyframe_payload` is
    /// present, persist the keyframe into [`BlobObjectStore`] with policy-appropriate
    /// GC protection.
    pub fn record_replay_frame(
        &mut self,
        instance_id: &str,
        frame: ReplayFrame,
        keyframe_payload: Option<&[u8]>,
    ) -> Result<ReplayFrame, CoordinatorError> {
        let inst = self
            .store
            .get_instance(instance_id)?
            .ok_or_else(|| GamePersistenceStoreError::InstanceNotFound(instance_id.to_owned()))?;
        let committed = self
            .store
            .append_replay_frame(instance_id, frame, keyframe_payload)?;
        if let Some(bytes) = keyframe_payload {
            let _ = self.persist_blob_and_pin(
                instance_id,
                &inst.policy,
                TrackedBlobKind::ReplayKeyframe { seq: committed.seq },
                bytes,
                None,
            )?;
        }
        Ok(committed)
    }

    /// Seal unsealed replay frames into a deterministic [`ReplaySegmentSummary`],
    /// pinning any optional audit blob under the instance's persistence policy.
    pub fn seal_replay_segment(
        &mut self,
        instance_id: &str,
        audit_blob_bytes: Option<&[u8]>,
    ) -> Result<ReplaySegmentSummary, CoordinatorError> {
        let inst = self
            .store
            .get_instance(instance_id)?
            .ok_or_else(|| GamePersistenceStoreError::InstanceNotFound(instance_id.to_owned()))?;
        let summary = self
            .store
            .seal_replay_segment(instance_id, audit_blob_bytes)?;
        if let Some(bytes) = audit_blob_bytes {
            let _ = self.persist_blob_and_pin(
                instance_id,
                &inst.policy,
                TrackedBlobKind::ReplayAudit {
                    segment_seq: summary.segment_seq,
                },
                bytes,
                None,
            )?;
        }
        Ok(summary)
    }

    /// Expire or close an [`InstancePersistencePolicy::Ephemeral`] instance:
    /// removes its transient `inst-ephemeral:<id>:lease` pin and tombstones all
    /// of its blobs at `(now_mono_ms, retraction_epoch)`.
    ///
    /// Blobs remain protected during `tombstone_grace_ms` and until every
    /// `required_peer` acknowledges `retraction_epoch`.
    ///
    /// Fails closed on any `AutoSaved` or `PinnedPermanent` instance!
    pub fn expire_ephemeral_instance(
        &mut self,
        instance_id: &str,
        now_mono_ms: u64,
        retraction_epoch: u64,
        force_close: bool,
    ) -> Result<usize, CoordinatorError> {
        let inst = self
            .store
            .get_instance(instance_id)?
            .ok_or_else(|| GamePersistenceStoreError::InstanceNotFound(instance_id.to_owned()))?;
        if !matches!(inst.policy, InstancePersistencePolicy::Ephemeral { .. }) {
            return Err(CoordinatorError::CannotExpireInstance {
                instance_id: instance_id.to_owned(),
                detail: format!(
                    "policy `{}` is locally owned and cannot expire",
                    inst.policy.kind_str()
                ),
            });
        }
        if !force_close
            && let Some(window) = self.ephemeral_windows.get(instance_id)
            && !window.is_expired(now_mono_ms)
        {
            return Err(CoordinatorError::CannotExpireInstance {
                instance_id: instance_id.to_owned(),
                detail: format!(
                    "session lease not yet expired at {now_mono_ms} ms (deadline {} ms)",
                    window.deadline_mono_ms
                ),
            });
        }

        let mut tombstoned = 0_usize;
        if let Some(blobs) = self.instance_blobs.get_mut(instance_id) {
            for blob in blobs {
                if blob.retired_by_retention {
                    continue;
                }
                if let Some(pin_label) = blob.explicit_pin_label.take() {
                    let _ = self.barrier.remove_explicit_pin(blob.blob_id, &pin_label);
                }
                if let Some(ref_label) = blob.live_ref_label.take() {
                    let _ = self.barrier.remove_live_reference(blob.blob_id, &ref_label);
                }
                if let Some(store_pin) = blob.storage_pin_label.take() {
                    let _ = self
                        .blob_store
                        .unpin_content(&blob.content_id, &store_pin)?;
                }
                self.barrier
                    .tombstone_blob(blob.blob_id, now_mono_ms, retraction_epoch)?;
                tombstoned = tombstoned.saturating_add(1);
            }
        }
        self.ephemeral_windows.remove(instance_id);
        Ok(tombstoned)
    }

    /// Monotonically promote an instance to [`InstancePersistencePolicy::PinnedPermanent`].
    ///
    /// Resurrects any previously tombstoned blobs cleanly (via
    /// `PartitionGcBarrier::add_live_reference`), attaches permanent
    /// `PartitionGcBarrier::add_explicit_pin` + `BlobObjectStore::pin_content`
    /// holds on EVERY blob of the instance, and removes any ephemeral lease window.
    pub fn promote_to_permanent(
        &mut self,
        instance_id: &str,
        pin_reason: impl Into<String>,
        pinned_by: [u8; 32],
        preserve_full_replay: bool,
        preserve_all_checkpoints: bool,
        replicate_to_hosted: bool,
        now_mono_ms: u64,
    ) -> Result<(InstanceRecord, PolicyTransitionRecord), CoordinatorError> {
        let pin_reason = pin_reason.into();
        let next_policy = InstancePersistencePolicy::PinnedPermanent {
            pin_reason: pin_reason.clone(),
            pinned_by,
            preserve_full_replay,
            preserve_all_checkpoints,
            replicate_to_hosted,
        };
        if next_policy.require_durability_lease_domain().is_ok() {
            return Err(GamePersistenceError::LocalOwnershipCannotExpire {
                policy: next_policy.kind_str(),
            }
            .into());
        }

        let (updated, record) = self.store.transition_policy(
            instance_id,
            next_policy,
            pin_reason.clone(),
            pinned_by,
            false,
            now_mono_ms,
        )?;

        self.ephemeral_windows.remove(instance_id);
        let perm_label = permanent_pin_label(instance_id, &pin_reason);
        if let Some(blobs) = self.instance_blobs.get_mut(instance_id) {
            for blob in blobs {
                // Never resurrect checkpoints already pruned out of `GP_AUTOSAVES` by rolling retention.
                if blob.retired_by_retention {
                    continue;
                }
                // Attach new permanent holds FIRST (zero unpinned window!), resurrecting any
                // pending whole-instance ephemeral tombstone cleanly.
                let live_label = format!("permanent-live:{instance_id}:{}", blob.blob_id.to_hex());
                self.barrier
                    .add_live_reference(blob.blob_id, live_label.clone())?;
                self.barrier
                    .add_explicit_pin(blob.blob_id, perm_label.clone())?;
                self.blob_store.pin_content(&blob.content_id, &perm_label)?;

                // Now remove any differing prior holds so no stale AutoSaved/Ephemeral pins leak.
                if let Some(old_live) = blob.live_ref_label.replace(live_label.clone())
                    && old_live != live_label
                {
                    let _ = self.barrier.remove_live_reference(blob.blob_id, &old_live);
                }
                if let Some(old_pin) = blob.explicit_pin_label.replace(perm_label.clone())
                    && old_pin != perm_label
                {
                    let _ = self.barrier.remove_explicit_pin(blob.blob_id, &old_pin);
                }
                if let Some(old_store_pin) = blob.storage_pin_label.replace(perm_label.clone())
                    && old_store_pin != perm_label
                {
                    let _ = self
                        .blob_store
                        .unpin_content(&blob.content_id, &old_store_pin)?;
                }
            }
        }
        Ok((updated, record))
    }

    /// Explicitly demote an instance with an audited [`PolicyTransitionRecord`].
    ///
    /// Fails closed if `reason` is blank or `actor` is zero. Updates ephemeral
    /// lease windows unconditionally (including 0-blob instances), removes prior
    /// pins, and applies the target policy's retention holds.
    pub fn demote_policy(
        &mut self,
        instance_id: &str,
        next_policy: &InstancePersistencePolicy,
        reason: impl Into<String>,
        actor: [u8; 32],
        now_mono_ms: u64,
        retraction_epoch: u64,
    ) -> Result<(InstanceRecord, PolicyTransitionRecord), CoordinatorError> {
        let (updated, record) = self.store.transition_policy(
            instance_id,
            next_policy.clone(),
            reason,
            actor,
            true,
            now_mono_ms,
        )?;

        // Update ephemeral lease window unconditionally BEFORE inspecting tracked blobs
        // so 0-blob instances install/remove `LocalLeaseWindow` accurately.
        match next_policy {
            InstancePersistencePolicy::Ephemeral {
                session_lease_ttl_ms,
                ..
            } => {
                let window = LocalLeaseWindow::new(now_mono_ms, *session_lease_ttl_ms)?;
                self.ephemeral_windows
                    .insert(instance_id.to_owned(), window);
            }
            InstancePersistencePolicy::AutoSaved { .. }
            | InstancePersistencePolicy::PinnedPermanent { .. } => {
                self.ephemeral_windows.remove(instance_id);
            }
        }

        if let Some(blobs) = self.instance_blobs.get_mut(instance_id) {
            for blob in blobs.iter_mut() {
                if blob.retired_by_retention {
                    continue;
                }
                if let Some(old_pin) = blob.explicit_pin_label.take() {
                    let _ = self.barrier.remove_explicit_pin(blob.blob_id, &old_pin);
                }
                if let Some(old_ref) = blob.live_ref_label.take() {
                    let _ = self.barrier.remove_live_reference(blob.blob_id, &old_ref);
                }
                if let Some(old_store_pin) = blob.storage_pin_label.take() {
                    let _ = self
                        .blob_store
                        .unpin_content(&blob.content_id, &old_store_pin)?;
                }
            }

            match &next_policy {
                InstancePersistencePolicy::Ephemeral { .. } => {
                    let eph_label = ephemeral_pin_label(instance_id);
                    for blob in blobs.iter_mut() {
                        if blob.retired_by_retention {
                            continue;
                        }
                        self.barrier
                            .add_explicit_pin(blob.blob_id, eph_label.clone())?;
                        blob.explicit_pin_label = Some(eph_label.clone());
                    }
                }
                InstancePersistencePolicy::AutoSaved {
                    keep_latest_checkpoints,
                    ..
                } => {
                    let keep = usize::try_from(*keep_latest_checkpoints)
                        .unwrap_or(usize::MAX)
                        .max(1);
                    let autosave_indices: Vec<usize> = blobs
                        .iter()
                        .enumerate()
                        .filter_map(|(i, b)| {
                            if b.retired_by_retention {
                                return None;
                            }
                            match b.kind {
                                TrackedBlobKind::Autosave {
                                    milestone: false, ..
                                } => Some(i),
                                _ => None,
                            }
                        })
                        .collect();
                    let prune_upto = autosave_indices.len().saturating_sub(keep);
                    let pruned_set: std::collections::BTreeSet<usize> =
                        autosave_indices.iter().take(prune_upto).copied().collect();

                    for (idx, blob) in blobs.iter_mut().enumerate() {
                        if blob.retired_by_retention {
                            continue;
                        }
                        if pruned_set.contains(&idx) {
                            blob.retired_by_retention = true;
                            self.barrier.tombstone_blob(
                                blob.blob_id,
                                now_mono_ms,
                                retraction_epoch,
                            )?;
                        } else {
                            let label = autosave_ref_label(instance_id, blob.kind);
                            self.barrier
                                .add_live_reference(blob.blob_id, label.clone())?;
                            self.blob_store.pin_content(&blob.content_id, &label)?;
                            blob.live_ref_label = Some(label.clone());
                            blob.storage_pin_label = Some(label);
                        }
                    }
                }
                InstancePersistencePolicy::PinnedPermanent { pin_reason, .. } => {
                    let perm_label = permanent_pin_label(instance_id, pin_reason);
                    for blob in blobs.iter_mut() {
                        if blob.retired_by_retention {
                            continue;
                        }
                        let live_label =
                            format!("permanent-live:{instance_id}:{}", blob.blob_id.to_hex());
                        self.barrier
                            .add_live_reference(blob.blob_id, live_label.clone())?;
                        self.barrier
                            .add_explicit_pin(blob.blob_id, perm_label.clone())?;
                        self.blob_store.pin_content(&blob.content_id, &perm_label)?;
                        blob.live_ref_label = Some(live_label);
                        blob.explicit_pin_label = Some(perm_label.clone());
                        blob.storage_pin_label = Some(perm_label.clone());
                    }
                }
            }
        }
        Ok((updated, record))
    }

    /// Execute a partition-safe Pass 4 GC sweep at monotonic tick `now_mono_ms`,
    /// removing physically collected blobs from [`Self::tracked_blobs`].
    pub fn run_gc_sweep(
        &mut self,
        now_mono_ms: u64,
    ) -> Result<BlobGcSweepReport, CoordinatorError> {
        let report = self
            .blob_store
            .execute_gc_sweep(&mut self.barrier, now_mono_ms)?;
        if !report.collected_blobs.is_empty() {
            let collected: std::collections::BTreeSet<BlobObjectId> =
                report.collected_blobs.iter().copied().collect();
            for blobs in self.instance_blobs.values_mut() {
                blobs.retain(|b| !collected.contains(&b.blob_id));
            }
            self.instance_blobs.retain(|_, blobs| !blobs.is_empty());
        }
        Ok(report)
    }

    fn persist_blob_and_pin(
        &mut self,
        instance_id: &str,
        policy: &InstancePersistencePolicy,
        kind: TrackedBlobKind,
        payload: &[u8],
        predecessor: Option<EnvelopeId>,
    ) -> Result<TrackedInstanceBlob, CoordinatorError> {
        let content_id = raw_content_id(payload);
        let logical_id = logical_blob_id_for_instance(instance_id);
        let blob_obj = BlobObjectV1 {
            logical_id,
            content_id,
            bao_chunk_log: 4,
            byte_len: u64::try_from(payload.len()).unwrap_or(u64::MAX),
            media_type: "application/octet-stream".to_owned(),
            encryption: BlobEncryptionProfile::Plaintext,
            residency_scope: BlobResidencyScope::Unscoped,
            metadata: None,
        };
        let context = format!(
            "instance-persistence:{instance_id}:{}",
            kind_context_tag(kind)
        );
        let opened = blob_obj.sign(self.graph_id, context, self.signer_id.clone(), &self.signer)?;
        let _ = self.blob_store.put_with_bytes(&opened, payload)?;
        if let Some(prev) = predecessor
            && prev != opened.id
        {
            self.blob_store.add_lineage(BlobLineageEdge {
                from: prev,
                to: opened.id,
                kind: BlobLineageKind::Succeeds,
            })?;
        }
        let blob_id = BlobObjectId::from_envelope_id(opened.id)?;

        let mut live_ref_label = None;
        let mut explicit_pin_label = None;
        let mut storage_pin_label = None;

        match policy {
            InstancePersistencePolicy::Ephemeral { .. } => {
                let label = ephemeral_pin_label(instance_id);
                self.barrier.add_explicit_pin(blob_id, label.clone())?;
                explicit_pin_label = Some(label);
            }
            InstancePersistencePolicy::AutoSaved { .. } => {
                let label = autosave_ref_label(instance_id, kind);
                self.barrier.add_live_reference(blob_id, label.clone())?;
                self.blob_store.pin_content(&content_id, &label)?;
                live_ref_label = Some(label.clone());
                storage_pin_label = Some(label);
            }
            InstancePersistencePolicy::PinnedPermanent { pin_reason, .. } => {
                let label = permanent_pin_label(instance_id, pin_reason);
                let live_label = format!("permanent-live:{instance_id}:{}", blob_id.to_hex());
                self.barrier
                    .add_live_reference(blob_id, live_label.clone())?;
                self.barrier.add_explicit_pin(blob_id, label.clone())?;
                self.blob_store.pin_content(&content_id, &label)?;
                live_ref_label = Some(live_label);
                explicit_pin_label = Some(label.clone());
                storage_pin_label = Some(label);
            }
        }

        let tracked = TrackedInstanceBlob {
            envelope_id: opened.id,
            blob_id,
            content_id,
            kind,
            live_ref_label,
            explicit_pin_label,
            storage_pin_label,
            retired_by_retention: false,
        };
        self.instance_blobs
            .entry(instance_id.to_owned())
            .or_default()
            .push(tracked.clone());
        Ok(tracked)
    }

    fn tombstone_autosave_seq(
        &mut self,
        instance_id: &str,
        seq: u64,
        now_mono_ms: u64,
        retraction_epoch: u64,
    ) -> Result<(), CoordinatorError> {
        if let Some(blobs) = self.instance_blobs.get_mut(instance_id) {
            for blob in blobs {
                if matches!(blob.kind, TrackedBlobKind::Autosave { seq: s, .. } if s == seq) {
                    blob.retired_by_retention = true;
                    if let Some(ref_label) = blob.live_ref_label.take() {
                        let _ = self.barrier.remove_live_reference(blob.blob_id, &ref_label);
                    }
                    if let Some(pin_label) = blob.explicit_pin_label.take() {
                        let _ = self.barrier.remove_explicit_pin(blob.blob_id, &pin_label);
                    }
                    if let Some(store_pin) = blob.storage_pin_label.take() {
                        let _ = self
                            .blob_store
                            .unpin_content(&blob.content_id, &store_pin)?;
                    }
                    self.barrier
                        .tombstone_blob(blob.blob_id, now_mono_ms, retraction_epoch)?;
                }
            }
        }
        Ok(())
    }
}

fn logical_blob_id_for_instance(instance_id: &str) -> LogicalBlobId {
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"developing-today/id/instance-logical-blob/v1\0");
    hasher.update(instance_id.as_bytes());
    LogicalBlobId::new(*hasher.finalize().as_bytes())
}

fn kind_context_tag(kind: TrackedBlobKind) -> String {
    match kind {
        TrackedBlobKind::Autosave { seq, .. } => format!("autosave:{seq}"),
        TrackedBlobKind::ReplayKeyframe { seq } => format!("replay-kf:{seq}"),
        TrackedBlobKind::ReplayAudit { segment_seq } => format!("replay-audit:{segment_seq}"),
    }
}

fn ephemeral_pin_label(instance_id: &str) -> String {
    truncate_gc_label(format!("inst-ephemeral:{instance_id}:lease"))
}

fn autosave_ref_label(instance_id: &str, kind: TrackedBlobKind) -> String {
    truncate_gc_label(format!("autosave:{instance_id}:{}", kind_context_tag(kind)))
}

fn permanent_pin_label(instance_id: &str, reason: &str) -> String {
    truncate_gc_label(format!("permanent:{instance_id}:{reason}"))
}

fn truncate_gc_label(mut s: String) -> String {
    if s.len() > 250 {
        let mut end = 250;
        while !s.is_char_boundary(end) {
            end = end.saturating_sub(1);
        }
        s.truncate(end);
    }
    s
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod proptests {
    use super::*;
    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(64))]

        #[test]
        fn truncate_gc_label_enforces_byte_cap_and_utf8_prefix(s in ".{0,400}") {
            let truncated = truncate_gc_label(s.clone());
            prop_assert!(truncated.len() <= 250);
            prop_assert!(s.starts_with(&truncated));
            if s.len() <= 250 {
                prop_assert_eq!(truncated, s);
            } else {
                prop_assert!(truncated.len() >= 247 || truncated.len() == s.len());
            }
        }

        #[test]
        fn pin_and_ref_labels_always_respect_cap(
            instance_id in ".{0,300}",
            reason in ".{0,300}",
            seq in any::<u64>(),
            milestone in any::<bool>(),
        ) {
            let eph = ephemeral_pin_label(&instance_id);
            let auto = autosave_ref_label(
                &instance_id,
                TrackedBlobKind::Autosave { seq, milestone },
            );
            let perm = permanent_pin_label(&instance_id, &reason);
            prop_assert!(eph.len() <= 250);
            prop_assert!(auto.len() <= 250);
            prop_assert!(perm.len() <= 250);
        }

        #[test]
        fn logical_blob_id_for_instance_is_deterministic_and_separates_ids(
            a in ".{0,128}",
            b in ".{0,128}",
        ) {
            let id_a1 = logical_blob_id_for_instance(&a);
            let id_a2 = logical_blob_id_for_instance(&a);
            prop_assert_eq!(id_a1, id_a2);
            if a != b {
                prop_assert_ne!(id_a1, logical_blob_id_for_instance(&b));
            }
        }
    }
}
