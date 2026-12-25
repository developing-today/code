//! Fenced reference-aware graph garbage collection (slice
//! A-GRAPH-9130-02, issue #10253; design part A §9 "#9130 — moderation,
//! deletion, and GC", statements S5.48 and S5.53).
//!
//! Shared objects may be removed only when no graph reference can still
//! reach them. Two races make a naive sweep unsafe:
//!
//! - a fresh reference can be created after the sweep enumerated its
//!   candidates, so the sweep would delete live bytes;
//! - an older, slower GC worker can finish after a newer worker (or a
//!   restart) already advanced the world, so its stale view would
//!   delete objects the newer state decided to keep.
//!
//! This module is the fencing core that closes both races. It models
//! the reference index as a generation-countered map and requires every
//! destructive step to carry a [`Fence`] — the pair of the
//! reference-index generation and the deletion generation the step was
//! planned against — and to compare-and-swap it against the index's
//! current fence before acting. Any reference creation, reference
//! removal, retention pin, or tombstone in between advances a
//! generation and invalidates the stale fence.
//!
//! Deletion is two-phase. An unreferenced object is first marked with
//! a deletion-generation tombstone; only a later plan, taken at a fence
//! at least the policy's generation distance past the tombstone and
//! after the policy's minimum tombstone age, may list the object as
//! collectable. A fresh reference clears the tombstone: the object is
//! live again and the whole cycle restarts.
//!
//! Physical deletion stays **disabled** in this slice, per the issue's
//! start trigger: [`ReferenceIndex::execute`] validates the fence and
//! then refuses with [`GcError::PhysicalDeletionDisabled`]. The
//! planner is the deliverable — an adapter that performs the physical
//! compare-and-delete against shared storage is enabled only once the
//! #9137 retention policy and #9084 reference-vs-copy contracts are
//! wired to real storage. Until then every plan is evidence, never an
//! irreversible action, and rollback is "keep every object", which is
//! the state this module always leaves behind.
//!
//! The crate root does not declare this module yet (slice 9110-09
//! wires graph exports); `tests/graph_gc_fencing.rs` includes it by
//! path, as with `graph_index`. It depends only on the standard
//! library: object and reference IDs are the 32-byte content/record
//! IDs the caller has already verified.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use id_core::hex::hex_encode;
use id_core::id_shape::{ContentId, HashProfile};
use id_core::signed_envelope::EnvelopeId;
use thiserror::Error;

/// A shared object's ID: the 32-byte content ID.
pub type ObjectId = [u8; 32];

/// A reference's ID: the 32-byte ID of the graph record that asserts
/// the reference.
pub type ReferenceId = [u8; 32];

/// A generation counter. Generations only move forward; a fence taken
/// at an older generation can never become valid again.
pub type Generation = u64;

/// Whether the physical compare-and-delete step may run. It may not:
/// this slice lands the fenced planner only (see the module docs).
pub const PHYSICAL_DELETION_ENABLED: bool = false;

/// The fence a planned GC step must present to execute.
///
/// Captures the reference-index generation and deletion generation observed
/// when the plan was made; execution compare-and-swaps this pair against the
/// index's current pair.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Fence {
    /// Reference-index generation at plan time.
    pub index_generation: Generation,
    /// Deletion generation at plan time.
    pub deletion_generation: Generation,
}

/// The retention policy a plan is made under: how far past a tombstone
/// the world must have moved, and how old the tombstone must be,
/// before the object may be listed as collectable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionPolicy {
    /// Minimum number of index generations that must pass after the
    /// tombstone before collection. A fresh reference advances the
    /// generation, so this is the window in which a racing reference
    /// invalidates the plan instead of racing a delete.
    pub min_generations_past_tombstone: Generation,
    /// Minimum age, in caller ticks, of the tombstone before
    /// collection.
    pub min_tombstone_age_ticks: u64,
}

impl RetentionPolicy {
    /// A policy with the given generation distance and tombstone age.
    pub const fn new(
        min_generations_past_tombstone: Generation,
        min_tombstone_age_ticks: u64,
    ) -> Self {
        Self {
            min_generations_past_tombstone,
            min_tombstone_age_ticks,
        }
    }
}

/// Why a plan keeps an object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepReason {
    /// At least one live reference reaches the object.
    Referenced,
    /// A retention pin covers the object at plan time.
    RetainedByPolicy,
    /// The object is unreferenced but has not completed the
    /// tombstone phase (no tombstone yet, or the policy's generation
    /// distance / tombstone age is not yet met).
    TombstonePending,
}

/// One object's planned action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanAction {
    /// Keep the object, for the stated reason.
    Keep(KeepReason),
    /// The object may be physically deleted, but only by an execution
    /// presenting the plan's fence while it is still current.
    Collect,
}

/// One row of a GC plan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PlanEntry {
    /// The object this row decides.
    pub object: ObjectId,
    /// The decided action.
    pub action: PlanAction,
}

/// A GC plan: the fence it was made against and one row per known
/// object, in object-ID order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GcPlan {
    /// The fence an execution of this plan must present.
    pub fence: Fence,
    /// One entry per object known to the index at plan time.
    pub entries: Vec<PlanEntry>,
}

impl GcPlan {
    /// The objects this plan lists as collectable, in plan order.
    pub fn collectable(&self) -> Vec<ObjectId> {
        self.entries
            .iter()
            .filter(|entry| entry.action == PlanAction::Collect)
            .map(|entry| entry.object)
            .collect()
    }

    /// Number of objects this plan marks as collectable, without allocating.
    #[must_use]
    pub fn collectable_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.action == PlanAction::Collect)
            .count()
    }

    /// Number of objects this plan keeps, without allocating.
    #[must_use]
    pub fn kept_count(&self) -> usize {
        self.entries.len().saturating_sub(self.collectable_count())
    }

    /// Whether the plan contains no tracked object entries.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// A deletion-generation tombstone on an unreferenced object.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Tombstone {
    /// Index generation at which the tombstone was written.
    index_generation: Generation,
    /// Deletion generation this tombstone belongs to.
    deletion_generation: Generation,
    /// Caller tick at which the tombstone was written.
    marked_at_tick: u64,
}

/// Per-object state in the reference index.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ObjectState {
    /// Live references reaching this object.
    references: BTreeSet<ReferenceId>,
    /// The object's tombstone, if it is in the deletion phase.
    tombstone: Option<Tombstone>,
    /// Retention pin: the object is retained at every tick strictly
    /// before this one; the pin expires at this tick.
    retained_until_tick: u64,
    /// Object size in bytes, recorded at first reference.
    size_bytes: u64,
}

/// Errors a fenced GC step can refuse with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GcError {
    /// The presented fence is not the index's current fence: the
    /// world moved after the plan was made, so the plan is void.
    StaleFence {
        /// The fence the step presented.
        presented: Fence,
        /// The index's current fence.
        current: Fence,
    },
    /// The fence was current, but physical deletion is disabled in
    /// this slice; the plan stands as evidence only.
    PhysicalDeletionDisabled,
    /// The named object is not known to the index.
    UnknownObject(ObjectId),
    /// The object still has live references and cannot enter the
    /// deletion phase.
    StillReferenced(ObjectId),
}

impl fmt::Display for GcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::StaleFence { presented, current } => write!(
                f,
                "stale GC fence: presented (index {}, deletion {}), current (index {}, deletion {})",
                presented.index_generation,
                presented.deletion_generation,
                current.index_generation,
                current.deletion_generation
            ),
            Self::PhysicalDeletionDisabled => {
                write!(f, "physical deletion is disabled for fenced graph GC")
            }
            Self::UnknownObject(object) => {
                write!(f, "unknown object {}", hex_id(object))
            }
            Self::StillReferenced(object) => {
                write!(f, "object {} still has live references", hex_id(object))
            }
        }
    }
}

impl std::error::Error for GcError {}

/// Lowercase hex of an ID, for error messages.
fn hex_id(id: &ObjectId) -> String {
    hex_encode(id)
}

/// The fenced reference index tracking known shared objects, live references,
/// retention pins, and tombstones under two generation counters.
///
/// Cloning the index models a restart reloading the persisted state:
/// generations and tombstones survive, so a fence taken before the restart is
/// judged against the same counters after it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReferenceIndex {
    /// Reference-index generation; advances on every mutation.
    index_generation: Generation,
    /// Deletion generation; advances on every tombstone.
    deletion_generation: Generation,
    /// Per-object state, by object ID.
    objects: BTreeMap<ObjectId, ObjectState>,
}

impl ReferenceIndex {
    /// An empty index at generation zero.
    pub fn new() -> Self {
        Self::default()
    }

    /// The current fence: the pair an execution must present.
    #[must_use]
    pub const fn fence(&self) -> Fence {
        Fence {
            index_generation: self.index_generation,
            deletion_generation: self.deletion_generation,
        }
    }

    /// Number of objects known to the index.
    pub fn object_count(&self) -> usize {
        self.objects.len()
    }

    /// Whether no objects are tracked by the index.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }

    /// Number of objects currently holding a deletion-generation tombstone.
    #[must_use]
    pub fn tombstoned_count(&self) -> usize {
        self.objects
            .values()
            .filter(|state| state.tombstone.is_some())
            .count()
    }

    /// Saturating total size in bytes across all objects known to the index.
    #[must_use]
    pub fn total_bytes(&self) -> u64 {
        self.objects
            .values()
            .fold(0u64, |acc, state| acc.saturating_add(state.size_bytes))
    }

    /// Whether the object is known to the index.
    pub fn contains(&self, object: &ObjectId) -> bool {
        self.objects.contains_key(object)
    }

    /// Whether at least one live reference reaches the object.
    pub fn is_referenced(&self, object: &ObjectId) -> bool {
        self.objects
            .get(object)
            .is_some_and(|state| !state.references.is_empty())
    }

    /// Record a reference from `reference` to `object`, creating the
    /// object entry on first reference. A fresh reference clears any
    /// tombstone: the object is live again. Returns the new index
    /// generation.
    pub fn add_reference(
        &mut self,
        object: ObjectId,
        reference: ReferenceId,
        size_bytes: u64,
        _now_tick: u64,
    ) -> Generation {
        let state = self.objects.entry(object).or_insert(ObjectState {
            references: BTreeSet::new(),
            tombstone: None,
            retained_until_tick: 0,
            size_bytes,
        });
        state.references.insert(reference);
        state.tombstone = None;
        self.index_generation += 1;
        self.index_generation
    }

    /// Remove a reference. Returns `true` if the reference was
    /// present. Removing the last reference does not delete anything:
    /// the object becomes eligible for the tombstone phase.
    pub fn remove_reference(&mut self, object: &ObjectId, reference: &ReferenceId) -> bool {
        let Some(state) = self.objects.get_mut(object) else {
            return false;
        };
        if state.references.remove(reference) {
            self.index_generation += 1;
            true
        } else {
            false
        }
    }

    /// Pin the object as retained at every tick before `until_tick`;
    /// the pin expires at `until_tick`.
    /// Returns `false` if the object is unknown.
    pub fn retain_until(&mut self, object: &ObjectId, until_tick: u64) -> bool {
        let Some(state) = self.objects.get_mut(object) else {
            return false;
        };
        if until_tick > state.retained_until_tick {
            state.retained_until_tick = until_tick;
            self.index_generation += 1;
        }
        true
    }

    /// Write the deletion-generation tombstone on an unreferenced
    /// object, starting its deletion phase. Returns the fence current
    /// after the tombstone.
    ///
    /// # Errors
    ///
    /// [`GcError::UnknownObject`] if the object is unknown, or
    /// [`GcError::StillReferenced`] if a live reference reaches it.
    pub fn tombstone(&mut self, object: &ObjectId, now_tick: u64) -> Result<Fence, GcError> {
        let Some(state) = self.objects.get_mut(object) else {
            return Err(GcError::UnknownObject(*object));
        };
        if !state.references.is_empty() {
            return Err(GcError::StillReferenced(*object));
        }
        if state.tombstone.is_none() {
            self.deletion_generation += 1;
            self.index_generation += 1;
            state.tombstone = Some(Tombstone {
                index_generation: self.index_generation,
                deletion_generation: self.deletion_generation,
                marked_at_tick: now_tick,
            });
        }
        Ok(self.fence())
    }

    /// Make a plan under `policy` at `now_tick`. Planning mutates
    /// nothing; the plan is valid only while its fence stays current.
    pub fn plan(&self, policy: &RetentionPolicy, now_tick: u64) -> GcPlan {
        let mut entries = Vec::with_capacity(self.objects.len());
        for (object, state) in &self.objects {
            let action = if !state.references.is_empty() {
                PlanAction::Keep(KeepReason::Referenced)
            } else if state.retained_until_tick > now_tick {
                PlanAction::Keep(KeepReason::RetainedByPolicy)
            } else if let Some(tombstone) = state.tombstone {
                let generations_past = self
                    .index_generation
                    .saturating_sub(tombstone.index_generation);
                let age = now_tick.saturating_sub(tombstone.marked_at_tick);
                if generations_past >= policy.min_generations_past_tombstone
                    && age >= policy.min_tombstone_age_ticks
                {
                    PlanAction::Collect
                } else {
                    PlanAction::Keep(KeepReason::TombstonePending)
                }
            } else {
                PlanAction::Keep(KeepReason::TombstonePending)
            };
            entries.push(PlanEntry {
                object: *object,
                action,
            });
        }
        GcPlan {
            fence: self.fence(),
            entries,
        }
    }

    /// Execute a plan: compare-and-swap the plan's fence against the
    /// index's current fence, then perform the physical deletions.
    ///
    /// In this slice the CAS runs and physical deletion then refuses:
    /// the start trigger keeps shared-object removal disabled until
    /// the retention and reference-vs-copy contracts are wired to real
    /// storage (see the module docs).
    ///
    /// # Errors
    ///
    /// [`GcError::StaleFence`] if the plan's fence is no longer
    /// current — a fresh reference, a removed reference, a retention
    /// pin, or a new tombstone landed after the plan was made, so
    /// nothing the plan decided may be acted on. Otherwise
    /// [`GcError::PhysicalDeletionDisabled`].
    pub fn execute(&mut self, plan: &GcPlan) -> Result<Vec<ObjectId>, GcError> {
        let current = self.fence();
        if plan.fence != current {
            return Err(GcError::StaleFence {
                presented: plan.fence,
                current,
            });
        }
        if !PHYSICAL_DELETION_ENABLED {
            return Err(GcError::PhysicalDeletionDisabled);
        }
        let collectable = plan.collectable();
        for object in &collectable {
            self.objects.remove(object);
        }
        self.index_generation += 1;
        Ok(collectable)
    }
}

// ============================================================================
// Partition-Safe Blob GC Pins & Deterministic Monotonic Sweeper (`IDEA-0519`)
// ============================================================================

/// Maximum byte length of a [`PeerReplicaId`] (`1..=128`).
pub const MAX_PEER_REPLICA_ID_BYTES: usize = 128;

/// Maximum byte length of a GC pin, reference, or migration holder label (`1..=256`).
pub const MAX_GC_LABEL_BYTES: usize = 256;

/// Canonical 32-byte `raw-blake3-256` identifier of a stored `id.blob/v1`
/// envelope object, ordered lexicographically for deterministic GC plans.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlobObjectId([u8; 32]);

impl BlobObjectId {
    /// Construct a [`BlobObjectId`] directly from 32 canonical digest bytes.
    #[must_use]
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// Borrow the raw 32-byte `raw-blake3-256` envelope digest.
    #[must_use]
    pub const fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }

    /// Convert a `raw-blake3-256` [`EnvelopeId`] into a [`BlobObjectId`],
    /// failing closed on any other hash profile.
    pub fn from_envelope_id(id: EnvelopeId) -> Result<Self, BlobGcBarrierError> {
        let profile = id.content_id().profile();
        if profile != HashProfile::RawBlake3_256 {
            return Err(BlobGcBarrierError::UnsupportedHashProfile(profile));
        }
        Ok(Self(*id.content_id().digest()))
    }

    /// Convert back to a `raw-blake3-256` [`EnvelopeId`].
    #[must_use]
    pub fn to_envelope_id(self) -> EnvelopeId {
        EnvelopeId::from_content_id(ContentId::new(HashProfile::RawBlake3_256, self.0))
    }

    /// Lowercase hexadecimal representation (64 ASCII bytes).
    #[must_use]
    pub fn to_hex(self) -> String {
        hex_encode(&self.0)
    }
}

impl fmt::Debug for BlobObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "BlobObjectId({})", self.to_hex())
    }
}

impl fmt::Display for BlobObjectId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_hex())
    }
}

/// Validated identifier of a peer replica participating in partition-safe GC.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PeerReplicaId(String);

impl PeerReplicaId {
    /// Construct a validated [`PeerReplicaId`] (`1..=128` non-blank bytes, no
    /// ASCII control characters).
    pub fn new(id: impl Into<String>) -> Result<Self, BlobGcBarrierError> {
        let raw = id.into();
        if raw.trim().is_empty()
            || raw.len() > MAX_PEER_REPLICA_ID_BYTES
            || raw.bytes().any(|b| b < 0x20 || b == 0x7f)
        {
            return Err(BlobGcBarrierError::InvalidPeerId);
        }
        Ok(Self(raw))
    }

    /// Borrow the peer identifier string slice.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for PeerReplicaId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// Machine-checkable reason a blob is retained and excluded from GC collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PinHoldReason {
    /// Blob is the source or target of an active migration (`Planned`, `Staged`,
    /// or `Committed` prior to `SourceUnpinned`).
    ActiveMigration,
    /// Blob has not yet entered the tombstone phase, its tombstone age is
    /// strictly less than `tombstone_grace_ms`, or monotonic clock regression
    /// was detected (`now_mono_ms < tombstoned_at_ms`).
    TombstoneGraceWindow,
    /// At least one required replica peer has not acknowledged a logical
    /// frontier epoch `>=` the blob's retraction/migration epoch.
    UnacknowledgedReplicaFrontier,
    /// A pending `id/succeeds` lineage successor involving this blob has not
    /// yet committed and cleared post-commit unpin/replication.
    LineageSuccessorPending,
    /// An explicit pin (barrier pin or storage-layer `pin_content` lease)
    /// protects this blob or its payload content digest.
    ExplicitPin,
    /// At least one live graph edge or root currently references this blob.
    LiveGraphReference,
}

/// One concrete retention hold preventing collection of `blob_id`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BlobGcPin {
    /// Retained blob object identifier.
    pub blob_id: BlobObjectId,
    /// Machine-checkable hold category.
    pub reason: PinHoldReason,
    /// Deterministic holder/provenance label (reference ID, migration ID,
    /// lagging peer ID, explicit pin label, or tombstone grace label).
    pub holder: String,
    /// Logical epoch required to clear this hold, if applicable.
    pub required_epoch: Option<u64>,
    /// Earliest monotonic millisecond tick at which a time-bounded hold may
    /// clear (diagnostic only; eligibility checks use `checked_sub`).
    pub hold_until_mono_ms: Option<u64>,
}

/// Recorded tombstone metadata for an unreferenced blob entering the grace phase.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlobTombstone {
    /// Caller monotonic clock tick (`ms`) at which the tombstone was recorded.
    pub tombstoned_at_ms: u64,
    /// Logical epoch at which the last reference was retracted or unpinned.
    pub retraction_epoch: u64,
}

/// Active migration pin record tracking source and optional target blobs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MigrationGcPinRecord {
    /// Deterministic migration identifier (e.g. `MigrationPlanId::to_hex()`).
    pub migration_id: String,
    /// Source blob protected across `Planned`/`Staged`/`Committed`.
    pub source_blob_id: BlobObjectId,
    /// Optional target blob protected once staged/committed.
    pub target_blob_id: Option<BlobObjectId>,
    /// Logical epoch associated with this migration.
    pub migration_epoch: u64,
}

/// Pending `id/succeeds` successor lineage pin record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PendingLineageRecord {
    /// Deterministic pending-lineage identifier.
    pub lineage_id: String,
    /// Predecessor blob identifier.
    pub source_blob_id: BlobObjectId,
    /// Optional successor blob identifier.
    pub target_blob_id: Option<BlobObjectId>,
    /// Logical epoch required before this lineage hold clears.
    pub required_epoch: u64,
}

/// Errors raised while mutating or validating a [`PartitionGcBarrier`].
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum BlobGcBarrierError {
    /// Peer replica identifier failed validation.
    #[error("peer replica ID must be 1..=128 non-blank control-free bytes")]
    InvalidPeerId,
    /// Peer frontier acknowledgement named a peer not in `required_peers`.
    #[error("unknown replica peer `{0}`")]
    UnknownPeer(PeerReplicaId),
    /// Peer frontier acknowledgement regressed below a previously acknowledged epoch.
    #[error("peer `{peer}` frontier epoch regression: reported {reported} < current {current}")]
    PeerEpochRegression {
        /// Peer whose frontier attempted to move backwards.
        peer: PeerReplicaId,
        /// Highest epoch previously acknowledged by `peer`.
        current: u64,
        /// Lower epoch reported in the rejected update.
        reported: u64,
    },
    /// Reference, pin, migration, or lineage label failed validation.
    #[error("GC label must be 1..=256 non-blank control-free bytes")]
    InvalidLabel,
    /// Attempted to tombstone a blob that still has live graph references.
    #[error("blob {0} still has live graph references and cannot be tombstoned")]
    BlobStillReferenced(BlobObjectId),
    /// Envelope ID used a hash profile other than `raw-blake3-256`.
    #[error("unsupported hash profile `{}` for BlobObjectId", .0.token())]
    UnsupportedHashProfile(HashProfile),
}

/// Errors returned by partition-safe blob GC planning and execution.
#[derive(Debug, Error)]
pub enum BlobGcError<E> {
    /// Barrier state validation failed.
    #[error("GC barrier error: {0}")]
    Barrier(#[from] BlobGcBarrierError),
    /// Executed sweep plan carries a stale `barrier_epoch`.
    #[error(
        "stale blob GC sweep plan: presented epoch {presented_epoch}, current epoch {current_epoch}"
    )]
    StaleSweepPlan {
        /// Epoch captured when the plan was built.
        presented_epoch: u64,
        /// Current barrier epoch.
        current_epoch: u64,
    },
    /// Storage state changed between planning and execution, adding a hold on a
    /// blob previously marked collectible.
    #[error("concurrent storage pin/change detected for blob {blob_id}; sweep aborted")]
    ConcurrentStoreChange {
        /// Blob whose protection state changed after planning.
        blob_id: BlobObjectId,
    },
    /// Underlying [`BlobGcStorage`] error.
    #[error("blob GC storage error: {0}")]
    Storage(E),
}

fn validate_gc_label(label: &str) -> Result<(), BlobGcBarrierError> {
    if label.trim().is_empty()
        || label.len() > MAX_GC_LABEL_BYTES
        || label.bytes().any(|b| b < 0x20 || b == 0x7f)
    {
        return Err(BlobGcBarrierError::InvalidLabel);
    }
    Ok(())
}

/// Partition-safe GC barrier coordinating live references, peer frontiers,
/// deterministic monotonic tombstone grace windows, active migrations, pending
/// `id/succeeds` lineage, and explicit pins (`IDEA-0519`).
///
/// Uses caller-supplied monotonic millisecond ticks (`now_mono_ms: u64`) and
/// logical epochs exclusively — never wall-clock `SystemTime::now()` or
/// `Instant::now()`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PartitionGcBarrier {
    tombstone_grace_ms: u64,
    barrier_epoch: u64,
    required_peers: BTreeSet<PeerReplicaId>,
    peer_acked_epochs: BTreeMap<PeerReplicaId, u64>,
    live_references: BTreeMap<BlobObjectId, BTreeSet<String>>,
    tombstones: BTreeMap<BlobObjectId, BlobTombstone>,
    explicit_pins: BTreeMap<BlobObjectId, BTreeSet<String>>,
    active_migrations: BTreeMap<String, MigrationGcPinRecord>,
    pending_lineages: BTreeMap<String, PendingLineageRecord>,
}

impl PartitionGcBarrier {
    /// Create a barrier with `tombstone_grace_ms` and the set of required
    /// replica peers whose frontier acknowledgements gate physical deletion.
    #[must_use]
    pub fn new(
        tombstone_grace_ms: u64,
        required_peers: impl IntoIterator<Item = PeerReplicaId>,
    ) -> Self {
        Self {
            tombstone_grace_ms,
            barrier_epoch: 0,
            required_peers: required_peers.into_iter().collect(),
            peer_acked_epochs: BTreeMap::new(),
            live_references: BTreeMap::new(),
            tombstones: BTreeMap::new(),
            explicit_pins: BTreeMap::new(),
            active_migrations: BTreeMap::new(),
            pending_lineages: BTreeMap::new(),
        }
    }

    /// Create a local-only barrier with zero remote replica peers.
    #[must_use]
    pub fn solo(tombstone_grace_ms: u64) -> Self {
        Self::new(tombstone_grace_ms, std::iter::empty())
    }

    /// Configured tombstone grace duration in monotonic milliseconds.
    #[must_use]
    pub const fn tombstone_grace_ms(&self) -> u64 {
        self.tombstone_grace_ms
    }

    /// Current monotonic barrier mutation epoch used to fence sweep plans.
    #[must_use]
    pub const fn barrier_epoch(&self) -> u64 {
        self.barrier_epoch
    }

    /// Required replica peers whose frontier acks gate collection.
    #[must_use]
    pub const fn required_peers(&self) -> &BTreeSet<PeerReplicaId> {
        &self.required_peers
    }

    /// Highest logical epoch acknowledged by `peer`, or `None` if unacknowledged.
    #[must_use]
    pub fn peer_acked_epoch(&self, peer: &PeerReplicaId) -> Option<u64> {
        self.peer_acked_epochs.get(peer).copied()
    }

    /// Current tombstone metadata recorded for `blob_id`, if any.
    #[must_use]
    pub fn tombstone_of(&self, blob_id: &BlobObjectId) -> Option<BlobTombstone> {
        self.tombstones.get(blob_id).copied()
    }

    /// Whether `blob_id` currently has at least one live graph reference.
    #[must_use]
    pub fn has_live_reference(&self, blob_id: &BlobObjectId) -> bool {
        self.live_references
            .get(blob_id)
            .is_some_and(|refs| !refs.is_empty())
    }

    /// Register a new required peer replica. Returns `true` if newly added;
    /// an unacknowledged newly added peer immediately blocks collection.
    pub fn register_required_peer(&mut self, peer: PeerReplicaId) -> bool {
        if self.required_peers.insert(peer) {
            self.bump_epoch();
            true
        } else {
            false
        }
    }

    /// Record a monotonic logical frontier acknowledgement from a required peer.
    ///
    /// Fails closed on unknown peers or backward epoch regressions.
    pub fn record_peer_frontier_ack(
        &mut self,
        peer: &PeerReplicaId,
        acked_epoch: u64,
    ) -> Result<(), BlobGcBarrierError> {
        if !self.required_peers.contains(peer) {
            return Err(BlobGcBarrierError::UnknownPeer(peer.clone()));
        }
        if let Some(&current) = self.peer_acked_epochs.get(peer) {
            if acked_epoch < current {
                return Err(BlobGcBarrierError::PeerEpochRegression {
                    peer: peer.clone(),
                    current,
                    reported: acked_epoch,
                });
            }
            if acked_epoch == current {
                return Ok(());
            }
        }
        self.peer_acked_epochs.insert(peer.clone(), acked_epoch);
        self.bump_epoch();
        Ok(())
    }

    /// Add a live graph reference to `blob_id`, immediately clearing any
    /// existing tombstone (resurrection) and advancing `barrier_epoch`.
    pub fn add_live_reference(
        &mut self,
        blob_id: BlobObjectId,
        ref_label: impl Into<String>,
    ) -> Result<(), BlobGcBarrierError> {
        let label = ref_label.into();
        validate_gc_label(&label)?;
        let inserted = self
            .live_references
            .entry(blob_id)
            .or_default()
            .insert(label);
        let cleared_tombstone = self.tombstones.remove(&blob_id).is_some();
        if inserted || cleared_tombstone {
            self.bump_epoch();
        }
        Ok(())
    }

    /// Remove a live graph reference from `blob_id`. Returns `true` if present.
    pub fn remove_live_reference(&mut self, blob_id: BlobObjectId, ref_label: &str) -> bool {
        let Some(refs) = self.live_references.get_mut(&blob_id) else {
            return false;
        };
        let removed = refs.remove(ref_label);
        if refs.is_empty() {
            self.live_references.remove(&blob_id);
        }
        if removed {
            self.bump_epoch();
        }
        removed
    }

    /// Record or conservatively tighten a tombstone on an unreferenced blob.
    ///
    /// Fails closed with [`BlobGcBarrierError::BlobStillReferenced`] if any
    /// live graph reference still reaches `blob_id`. Re-tombstoning takes
    /// `max(old, new)` for both `tombstoned_at_ms` and `retraction_epoch` so
    /// grace windows and peer epoch requirements can never be shortened.
    pub fn tombstone_blob(
        &mut self,
        blob_id: BlobObjectId,
        tombstoned_at_ms: u64,
        retraction_epoch: u64,
    ) -> Result<(), BlobGcBarrierError> {
        if self.has_live_reference(&blob_id) {
            return Err(BlobGcBarrierError::BlobStillReferenced(blob_id));
        }
        let next = match self.tombstones.get(&blob_id) {
            Some(prev) => BlobTombstone {
                tombstoned_at_ms: prev.tombstoned_at_ms.max(tombstoned_at_ms),
                retraction_epoch: prev.retraction_epoch.max(retraction_epoch),
            },
            None => BlobTombstone {
                tombstoned_at_ms,
                retraction_epoch,
            },
        };
        self.tombstones.insert(blob_id, next);
        self.bump_epoch();
        Ok(())
    }

    /// Attach an explicit operator/lease pin to `blob_id`.
    pub fn add_explicit_pin(
        &mut self,
        blob_id: BlobObjectId,
        pin_label: impl Into<String>,
    ) -> Result<(), BlobGcBarrierError> {
        let label = pin_label.into();
        validate_gc_label(&label)?;
        if self.explicit_pins.entry(blob_id).or_default().insert(label) {
            self.bump_epoch();
        }
        Ok(())
    }

    /// Remove an explicit pin from `blob_id`. Returns `true` if present.
    pub fn remove_explicit_pin(&mut self, blob_id: BlobObjectId, pin_label: &str) -> bool {
        let Some(pins) = self.explicit_pins.get_mut(&blob_id) else {
            return false;
        };
        let removed = pins.remove(pin_label);
        if pins.is_empty() {
            self.explicit_pins.remove(&blob_id);
        }
        if removed {
            self.bump_epoch();
        }
        removed
    }

    /// Register or update an active migration pin holding both `source_blob_id`
    /// and optional `target_blob_id`.
    pub fn pin_active_migration(
        &mut self,
        migration_id: impl Into<String>,
        source_blob_id: BlobObjectId,
        target_blob_id: Option<BlobObjectId>,
        migration_epoch: u64,
    ) -> Result<(), BlobGcBarrierError> {
        let id = migration_id.into();
        validate_gc_label(&id)?;
        let record = MigrationGcPinRecord {
            migration_id: id.clone(),
            source_blob_id,
            target_blob_id,
            migration_epoch,
        };
        let changed = self.active_migrations.get(&id) != Some(&record);
        if changed {
            self.active_migrations.insert(id, record);
            self.bump_epoch();
        }
        Ok(())
    }

    /// Release an active migration pin (called on `SourceUnpinned` or `Aborted`).
    pub fn release_active_migration(&mut self, migration_id: &str) -> bool {
        if self.active_migrations.remove(migration_id).is_some() {
            self.bump_epoch();
            true
        } else {
            false
        }
    }

    /// Register or update a pending `id/succeeds` successor lineage pin.
    pub fn pin_pending_lineage(
        &mut self,
        lineage_id: impl Into<String>,
        source_blob_id: BlobObjectId,
        target_blob_id: Option<BlobObjectId>,
        required_epoch: u64,
    ) -> Result<(), BlobGcBarrierError> {
        let id = lineage_id.into();
        validate_gc_label(&id)?;
        let record = PendingLineageRecord {
            lineage_id: id.clone(),
            source_blob_id,
            target_blob_id,
            required_epoch,
        };
        let changed = self.pending_lineages.get(&id) != Some(&record);
        if changed {
            self.pending_lineages.insert(id, record);
            self.bump_epoch();
        }
        Ok(())
    }

    /// Clear a pending `id/succeeds` successor lineage pin.
    pub fn clear_pending_lineage(&mut self, lineage_id: &str) -> bool {
        if self.pending_lineages.remove(lineage_id).is_some() {
            self.bump_epoch();
            true
        } else {
            false
        }
    }

    /// Evaluate every active retention hold preventing collection of `blob_id`
    /// at monotonic clock tick `now_mono_ms`.
    ///
    /// Never short-circuits: returns all active holds (sorted and deduplicated).
    /// An empty return vector means `blob_id` is safe to collect.
    #[must_use]
    pub fn evaluate_pins_for_blob(
        &self,
        blob_id: BlobObjectId,
        store_pins: &[BlobGcPin],
        now_mono_ms: u64,
    ) -> Vec<BlobGcPin> {
        let mut pins = Vec::new();

        // 1. Storage-durable pins (e.g. `BLOB_PINS` and `BLOB_MIGRATION_PINS`).
        for pin in store_pins {
            if pin.blob_id == blob_id {
                pins.push(pin.clone());
            }
        }

        // 2. Live graph references.
        if let Some(refs) = self.live_references.get(&blob_id) {
            for label in refs {
                pins.push(BlobGcPin {
                    blob_id,
                    reason: PinHoldReason::LiveGraphReference,
                    holder: label.clone(),
                    required_epoch: None,
                    hold_until_mono_ms: None,
                });
            }
        }

        // 3. Explicit barrier pins.
        if let Some(explicit) = self.explicit_pins.get(&blob_id) {
            for label in explicit {
                pins.push(BlobGcPin {
                    blob_id,
                    reason: PinHoldReason::ExplicitPin,
                    holder: label.clone(),
                    required_epoch: None,
                    hold_until_mono_ms: None,
                });
            }
        }

        // 4. Active migration holds (both source and target).
        for mig in self.active_migrations.values() {
            if mig.source_blob_id == blob_id || mig.target_blob_id == Some(blob_id) {
                pins.push(BlobGcPin {
                    blob_id,
                    reason: PinHoldReason::ActiveMigration,
                    holder: mig.migration_id.clone(),
                    required_epoch: Some(mig.migration_epoch),
                    hold_until_mono_ms: None,
                });
            }
        }

        // 5. Pending `id/succeeds` lineage holds (both source and target).
        for lin in self.pending_lineages.values() {
            if lin.source_blob_id == blob_id || lin.target_blob_id == Some(blob_id) {
                pins.push(BlobGcPin {
                    blob_id,
                    reason: PinHoldReason::LineageSuccessorPending,
                    holder: lin.lineage_id.clone(),
                    required_epoch: Some(lin.required_epoch),
                    hold_until_mono_ms: None,
                });
            }
        }

        // 6. Two-phase tombstone grace check with monotonic clock-regression guard.
        match self.tombstones.get(&blob_id) {
            None => {
                pins.push(BlobGcPin {
                    blob_id,
                    reason: PinHoldReason::TombstoneGraceWindow,
                    holder: "untombstoned".to_owned(),
                    required_epoch: None,
                    hold_until_mono_ms: None,
                });
            }
            Some(tombstone) => {
                let hold_until = tombstone
                    .tombstoned_at_ms
                    .checked_add(self.tombstone_grace_ms);
                match now_mono_ms.checked_sub(tombstone.tombstoned_at_ms) {
                    None => {
                        // Monotonic clock regression ALWAYS fails closed, even
                        // when `tombstone_grace_ms == 0`.
                        pins.push(BlobGcPin {
                            blob_id,
                            reason: PinHoldReason::TombstoneGraceWindow,
                            holder: "clock-regression".to_owned(),
                            required_epoch: Some(tombstone.retraction_epoch),
                            hold_until_mono_ms: hold_until,
                        });
                    }
                    Some(elapsed) if elapsed < self.tombstone_grace_ms => {
                        pins.push(BlobGcPin {
                            blob_id,
                            reason: PinHoldReason::TombstoneGraceWindow,
                            holder: "grace-window-active".to_owned(),
                            required_epoch: Some(tombstone.retraction_epoch),
                            hold_until_mono_ms: hold_until,
                        });
                    }
                    Some(_) => {}
                }
            }
        }

        // 7. Required peer replica frontier acknowledgements.
        match self.tombstones.get(&blob_id) {
            Some(tombstone) => {
                for peer in &self.required_peers {
                    let acked = self.peer_acked_epochs.get(peer).copied();
                    if acked.is_none_or(|ep| ep < tombstone.retraction_epoch) {
                        pins.push(BlobGcPin {
                            blob_id,
                            reason: PinHoldReason::UnacknowledgedReplicaFrontier,
                            holder: peer.as_str().to_owned(),
                            required_epoch: Some(tombstone.retraction_epoch),
                            hold_until_mono_ms: None,
                        });
                    }
                }
            }
            None => {
                for peer in &self.required_peers {
                    if !self.peer_acked_epochs.contains_key(peer) {
                        pins.push(BlobGcPin {
                            blob_id,
                            reason: PinHoldReason::UnacknowledgedReplicaFrontier,
                            holder: peer.as_str().to_owned(),
                            required_epoch: None,
                            hold_until_mono_ms: None,
                        });
                    }
                }
            }
        }

        pins.sort();
        pins.dedup();
        pins
    }

    const fn bump_epoch(&mut self) {
        self.barrier_epoch = self.barrier_epoch.saturating_add(1);
    }
}

/// One stored blob object observed in [`BlobGcStorage::gc_inventory`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlobGcInventoryEntry {
    /// Stored `id.blob/v1` envelope identifier.
    pub blob_id: BlobObjectId,
    /// Raw 32-byte `raw-blake3-256` content digest referenced by this blob.
    pub content_id: [u8; 32],
    /// Actual payload byte length stored on disk (`0` when `has_payload == false`).
    pub payload_bytes: u64,
    /// Whether the underlying payload bytes exist in storage.
    pub has_payload: bool,
}

/// One blob eligible for physical collection in a [`BlobGcSweepPlan`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlobGcCollectibleEntry {
    /// Collectible blob object identifier.
    pub blob_id: BlobObjectId,
    /// Content digest referenced by this blob.
    pub content_id: [u8; 32],
    /// Payload bytes that would be freed if no retained blob/pin shares `content_id`.
    pub reclaimable_payload_bytes: u64,
    /// Retraction epoch verified across all required peers.
    pub retraction_epoch: u64,
}

/// One blob retained by a [`BlobGcSweepPlan`] alongside every active hold reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobGcRetainedEntry {
    /// Retained blob object identifier.
    pub blob_id: BlobObjectId,
    /// Content digest referenced by this blob.
    pub content_id: [u8; 32],
    /// Stored payload byte length (`0` if metadata-only).
    pub stored_payload_bytes: u64,
    /// All active holds preventing collection (non-empty).
    pub pins: Vec<BlobGcPin>,
    /// Deduplicated set of active [`PinHoldReason`] categories.
    pub reasons: BTreeSet<PinHoldReason>,
}

/// Deterministic, fenced plan produced by [`plan_blob_gc_sweep`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobGcSweepPlan {
    /// Caller monotonic tick (`ms`) at which this plan was evaluated.
    pub evaluated_at_mono_ms: u64,
    /// Barrier epoch fencing execution of this plan.
    pub barrier_epoch: u64,
    /// Collectible blob entries in canonical `BlobObjectId` order.
    pub collectible: Vec<BlobGcCollectibleEntry>,
    /// Retained blob entries in canonical `BlobObjectId` order.
    pub retained: Vec<BlobGcRetainedEntry>,
    /// Exact deduplication-aware payload bytes expected to be freed by execution.
    pub estimated_bytes_reclaimable: u64,
}

/// Raw deletion counts returned by [`BlobGcStorage::gc_delete_blobs`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobGcDeletionOutcome {
    /// Canonical sorted list of blob objects physically removed from storage.
    pub collected_blobs: Vec<BlobObjectId>,
    /// Number of unique payload entries physically removed from storage.
    pub payloads_deleted: usize,
    /// Exact total payload bytes reclaimed.
    pub bytes_collected: u64,
}

/// Complete audit report returned by [`execute_blob_gc_sweep`] and
/// [`execute_planned_blob_gc_sweep`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlobGcSweepReport {
    /// Caller monotonic tick (`ms`) at which the sweep was planned/executed.
    pub executed_at_mono_ms: u64,
    /// Barrier epoch verified before executing deletions.
    pub plan_barrier_epoch: u64,
    /// Canonical sorted list of blob objects physically deleted.
    pub collected_blobs: Vec<BlobObjectId>,
    /// Count of collected blob objects (`collected_blobs.len()`).
    pub objects_collected: usize,
    /// Count of unique stored payloads physically deleted.
    pub payloads_deleted: usize,
    /// Exact total payload bytes freed from storage.
    pub bytes_collected: u64,
    /// Retained blobs and their exact hold reasons.
    pub retained: Vec<BlobGcRetainedEntry>,
    /// Count of retained blob objects (`retained.len()`).
    pub retained_count: usize,
    /// Number of retained blobs carrying each [`PinHoldReason`].
    pub retained_by_reason: BTreeMap<PinHoldReason, usize>,
}

/// Storage backend contract wiring durable blob storage (such as
/// `BlobObjectStore`) into partition-safe GC planning and execution.
pub trait BlobGcStorage {
    /// Storage backend error type.
    type Error: fmt::Debug + fmt::Display;

    /// Snapshot all stored blob objects in deterministic order.
    fn gc_inventory(&self) -> Result<Vec<BlobGcInventoryEntry>, Self::Error>;

    /// Return all storage-durable retention pins covering blobs in storage.
    fn gc_store_pins(&self) -> Result<Vec<BlobGcPin>, Self::Error>;

    /// Return all 32-byte `raw-blake3-256` content digests currently pinned at
    /// the storage layer (including explicit content pins and active migrations).
    fn gc_pinned_contents(&self) -> Result<BTreeSet<[u8; 32]>, Self::Error>;

    /// Atomically delete `collectible` blob objects, removing touching lineage
    /// edges and deleting payload bytes ONLY when no surviving blob, no entry
    /// in `protected_contents`, and no active storage pin references that digest.
    fn gc_delete_blobs(
        &self,
        collectible: &[BlobObjectId],
        protected_blobs: &BTreeSet<BlobObjectId>,
        protected_contents: &BTreeSet<[u8; 32]>,
    ) -> Result<BlobGcDeletionOutcome, Self::Error>;
}

/// Compute a deterministic, non-mutating [`BlobGcSweepPlan`] against `store`
/// and `barrier` at caller monotonic tick `now_mono_ms`.
pub fn plan_blob_gc_sweep<S: BlobGcStorage>(
    store: &S,
    barrier: &PartitionGcBarrier,
    now_mono_ms: u64,
) -> Result<BlobGcSweepPlan, BlobGcError<S::Error>> {
    let inventory = store.gc_inventory().map_err(BlobGcError::Storage)?;
    let store_pins = store.gc_store_pins().map_err(BlobGcError::Storage)?;
    let store_pinned_contents = store.gc_pinned_contents().map_err(BlobGcError::Storage)?;

    let mut by_id: BTreeMap<BlobObjectId, BlobGcInventoryEntry> = BTreeMap::new();
    for entry in inventory {
        by_id.insert(entry.blob_id, entry);
    }

    let mut store_pins_by_blob: BTreeMap<BlobObjectId, Vec<BlobGcPin>> = BTreeMap::new();
    for pin in store_pins {
        store_pins_by_blob.entry(pin.blob_id).or_default().push(pin);
    }

    let mut collectible = Vec::new();
    let mut retained = Vec::new();
    let mut surviving_contents: BTreeSet<[u8; 32]> = store_pinned_contents;

    for (blob_id, entry) in &by_id {
        let s_pins = store_pins_by_blob
            .get(blob_id)
            .map_or(&[][..], Vec::as_slice);
        let pins = barrier.evaluate_pins_for_blob(*blob_id, s_pins, now_mono_ms);
        if pins.is_empty() {
            let retraction_epoch = barrier
                .tombstone_of(blob_id)
                .map_or(0, |t| t.retraction_epoch);
            collectible.push(BlobGcCollectibleEntry {
                blob_id: *blob_id,
                content_id: entry.content_id,
                reclaimable_payload_bytes: if entry.has_payload {
                    entry.payload_bytes
                } else {
                    0
                },
                retraction_epoch,
            });
        } else {
            surviving_contents.insert(entry.content_id);
            let reasons: BTreeSet<PinHoldReason> = pins.iter().map(|p| p.reason).collect();
            retained.push(BlobGcRetainedEntry {
                blob_id: *blob_id,
                content_id: entry.content_id,
                stored_payload_bytes: if entry.has_payload {
                    entry.payload_bytes
                } else {
                    0
                },
                pins,
                reasons,
            });
        }
    }

    // Deduplication-aware byte estimate: count each payload content_id that is
    // not shared with any retained blob or store pin exactly once.
    let mut counted_contents: BTreeSet<[u8; 32]> = BTreeSet::new();
    let mut estimated_bytes_reclaimable: u64 = 0;
    for entry in &mut collectible {
        if surviving_contents.contains(&entry.content_id) {
            entry.reclaimable_payload_bytes = 0;
        } else if entry.reclaimable_payload_bytes > 0 && counted_contents.insert(entry.content_id) {
            estimated_bytes_reclaimable =
                estimated_bytes_reclaimable.saturating_add(entry.reclaimable_payload_bytes);
        }
    }

    Ok(BlobGcSweepPlan {
        evaluated_at_mono_ms: now_mono_ms,
        barrier_epoch: barrier.barrier_epoch(),
        collectible,
        retained,
        estimated_bytes_reclaimable,
    })
}

/// Execute a previously planned [`BlobGcSweepPlan`] after checking the barrier
/// epoch fence and re-verifying live storage pins/inventory to close any
/// plan-to-execute race window.
pub fn execute_planned_blob_gc_sweep<S: BlobGcStorage>(
    store: &S,
    barrier: &mut PartitionGcBarrier,
    plan: &BlobGcSweepPlan,
) -> Result<BlobGcSweepReport, BlobGcError<S::Error>> {
    let current_epoch = barrier.barrier_epoch();
    if plan.barrier_epoch != current_epoch {
        return Err(BlobGcError::StaleSweepPlan {
            presented_epoch: plan.barrier_epoch,
            current_epoch,
        });
    }

    let live_inventory = store.gc_inventory().map_err(BlobGcError::Storage)?;
    let live_store_pins = store.gc_store_pins().map_err(BlobGcError::Storage)?;
    let live_pinned_contents = store.gc_pinned_contents().map_err(BlobGcError::Storage)?;

    let mut live_pins_by_blob: BTreeMap<BlobObjectId, Vec<BlobGcPin>> = BTreeMap::new();
    for pin in live_store_pins {
        live_pins_by_blob.entry(pin.blob_id).or_default().push(pin);
    }

    let collectible_set: BTreeSet<BlobObjectId> =
        plan.collectible.iter().map(|e| e.blob_id).collect();
    for blob_id in &collectible_set {
        let s_pins = live_pins_by_blob
            .get(blob_id)
            .map_or(&[][..], Vec::as_slice);
        let pins = barrier.evaluate_pins_for_blob(*blob_id, s_pins, plan.evaluated_at_mono_ms);
        if !pins.is_empty() {
            return Err(BlobGcError::ConcurrentStoreChange { blob_id: *blob_id });
        }
    }

    // Protect EVERY live inventory blob not in `collectible_set` (including any
    // newly arrived blob sharing a collectible content digest!) and all pinned
    // content digests.
    let mut protected_blobs: BTreeSet<BlobObjectId> =
        plan.retained.iter().map(|e| e.blob_id).collect();
    let mut protected_contents: BTreeSet<[u8; 32]> = live_pinned_contents;
    for entry in &live_inventory {
        if !collectible_set.contains(&entry.blob_id) {
            protected_blobs.insert(entry.blob_id);
            protected_contents.insert(entry.content_id);
        }
    }

    let collectible_ids: Vec<BlobObjectId> = collectible_set.into_iter().collect();
    let outcome = if collectible_ids.is_empty() {
        BlobGcDeletionOutcome {
            collected_blobs: Vec::new(),
            payloads_deleted: 0,
            bytes_collected: 0,
        }
    } else {
        store
            .gc_delete_blobs(&collectible_ids, &protected_blobs, &protected_contents)
            .map_err(BlobGcError::Storage)?
    };

    if !outcome.collected_blobs.is_empty() {
        for collected in &outcome.collected_blobs {
            barrier.tombstones.remove(collected);
        }
        barrier.bump_epoch();
    }

    let mut retained_by_reason: BTreeMap<PinHoldReason, usize> = BTreeMap::new();
    for entry in &plan.retained {
        for reason in &entry.reasons {
            *retained_by_reason.entry(*reason).or_insert(0) += 1;
        }
    }

    let objects_collected = outcome.collected_blobs.len();
    let retained_count = plan.retained.len();
    Ok(BlobGcSweepReport {
        executed_at_mono_ms: plan.evaluated_at_mono_ms,
        plan_barrier_epoch: plan.barrier_epoch,
        collected_blobs: outcome.collected_blobs,
        objects_collected,
        payloads_deleted: outcome.payloads_deleted,
        bytes_collected: outcome.bytes_collected,
        retained: plan.retained.clone(),
        retained_count,
        retained_by_reason,
    })
}

/// Plan and immediately execute a partition-safe blob GC sweep at `now_mono_ms`.
pub fn execute_blob_gc_sweep<S: BlobGcStorage>(
    store: &S,
    barrier: &mut PartitionGcBarrier,
    now_mono_ms: u64,
) -> Result<BlobGcSweepReport, BlobGcError<S::Error>> {
    let plan = plan_blob_gc_sweep(store, barrier, now_mono_ms)?;
    execute_planned_blob_gc_sweep(store, barrier, &plan)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    struct MockBlobStorage {
        objects: RefCell<BTreeMap<BlobObjectId, [u8; 32]>>,
        payloads: RefCell<BTreeMap<[u8; 32], Vec<u8>>>,
        pins: RefCell<Vec<BlobGcPin>>,
        pinned_contents: RefCell<BTreeSet<[u8; 32]>>,
    }

    impl MockBlobStorage {
        fn insert(&self, id: BlobObjectId, content: [u8; 32], bytes: Vec<u8>) {
            self.objects.borrow_mut().insert(id, content);
            self.payloads.borrow_mut().entry(content).or_insert(bytes);
        }
    }

    impl BlobGcStorage for MockBlobStorage {
        type Error = String;

        fn gc_inventory(&self) -> Result<Vec<BlobGcInventoryEntry>, Self::Error> {
            let payloads = self.payloads.borrow();
            Ok(self
                .objects
                .borrow()
                .iter()
                .map(|(blob_id, content_id)| {
                    let payload = payloads.get(content_id);
                    BlobGcInventoryEntry {
                        blob_id: *blob_id,
                        content_id: *content_id,
                        payload_bytes: payload.map_or(0, |p| p.len() as u64),
                        has_payload: payload.is_some(),
                    }
                })
                .collect())
        }

        fn gc_store_pins(&self) -> Result<Vec<BlobGcPin>, Self::Error> {
            Ok(self.pins.borrow().clone())
        }

        fn gc_pinned_contents(&self) -> Result<BTreeSet<[u8; 32]>, Self::Error> {
            Ok(self.pinned_contents.borrow().clone())
        }

        fn gc_delete_blobs(
            &self,
            collectible: &[BlobObjectId],
            protected_blobs: &BTreeSet<BlobObjectId>,
            protected_contents: &BTreeSet<[u8; 32]>,
        ) -> Result<BlobGcDeletionOutcome, Self::Error> {
            let mut objects = self.objects.borrow_mut();
            let mut payloads = self.payloads.borrow_mut();
            let mut collected = Vec::new();
            let mut affected_contents = BTreeSet::new();
            for id in collectible {
                if protected_blobs.contains(id) {
                    return Err(format!("attempted to delete protected blob {id}"));
                }
                if let Some(cid) = objects.remove(id) {
                    collected.push(*id);
                    affected_contents.insert(cid);
                }
            }
            collected.sort();
            let remaining_contents: BTreeSet<[u8; 32]> = objects.values().copied().collect();
            let mut payloads_deleted = 0usize;
            let mut bytes_collected = 0u64;
            for cid in affected_contents {
                if !protected_contents.contains(&cid)
                    && !remaining_contents.contains(&cid)
                    && let Some(removed) = payloads.remove(&cid)
                {
                    payloads_deleted += 1;
                    bytes_collected = bytes_collected.saturating_add(removed.len() as u64);
                }
            }
            Ok(BlobGcDeletionOutcome {
                collected_blobs: collected,
                payloads_deleted,
                bytes_collected,
            })
        }
    }

    #[test]
    fn clock_regression_and_overflow_fail_closed_even_when_grace_is_zero() {
        let store = MockBlobStorage::default();
        let b1 = BlobObjectId::from_bytes([1u8; 32]);
        let b2 = BlobObjectId::from_bytes([2u8; 32]);
        store.insert(b1, [0x11; 32], vec![0u8; 100]);
        store.insert(b2, [0x22; 32], vec![0u8; 200]);

        // Zero grace period still fails closed on clock regression (now < tombstoned_at_ms).
        let mut barrier = PartitionGcBarrier::solo(0);
        barrier.tombstone_blob(b1, 500, 1).unwrap();
        let plan_reg = plan_blob_gc_sweep(&store, &barrier, 499).unwrap();
        assert_eq!(plan_reg.collectible.len(), 0);
        let b1_ret = plan_reg.retained.iter().find(|r| r.blob_id == b1).unwrap();
        assert!(
            b1_ret
                .reasons
                .contains(&PinHoldReason::TombstoneGraceWindow)
        );

        // Exact boundary now == tombstoned_at_ms collects b1 while untombstoned b2 stays retained.
        let plan_ok = plan_blob_gc_sweep(&store, &barrier, 500).unwrap();
        assert_eq!(plan_ok.collectible.len(), 1);
        assert_eq!(plan_ok.collectible[0].blob_id, b1);
        assert_eq!(plan_ok.estimated_bytes_reclaimable, 100);

        // Overflow guard: tombstoned near u64::MAX never wraps around to collect early.
        let mut overflow_barrier = PartitionGcBarrier::solo(10);
        overflow_barrier
            .tombstone_blob(b2, u64::MAX - 5, 1)
            .unwrap();
        let plan_max = plan_blob_gc_sweep(&store, &overflow_barrier, u64::MAX).unwrap();
        assert_eq!(plan_max.collectible.len(), 0);
        assert!(
            plan_max
                .retained
                .iter()
                .find(|r| r.blob_id == b2)
                .unwrap()
                .reasons
                .contains(&PinHoldReason::TombstoneGraceWindow)
        );
    }

    #[test]
    fn peer_partition_epoch_regression_and_stale_plan_checks() {
        let store = MockBlobStorage::default();
        let b1 = BlobObjectId::from_bytes([10u8; 32]);
        store.insert(b1, [0xAA; 32], vec![7u8; 64]);

        let peer_a = PeerReplicaId::new("host-a").unwrap();
        let peer_b = PeerReplicaId::new("host-b").unwrap();
        let unknown = PeerReplicaId::new("host-rogue").unwrap();

        let mut barrier = PartitionGcBarrier::new(100, [peer_a.clone(), peer_b.clone()]);
        assert_eq!(
            barrier.record_peer_frontier_ack(&unknown, 1),
            Err(BlobGcBarrierError::UnknownPeer(unknown))
        );

        barrier.add_live_reference(b1, "edge:root").unwrap();
        assert_eq!(
            barrier.tombstone_blob(b1, 1_000, 5),
            Err(BlobGcBarrierError::BlobStillReferenced(b1))
        );
        assert!(barrier.remove_live_reference(b1, "edge:root"));
        barrier.tombstone_blob(b1, 1_000, 5).unwrap();

        barrier.record_peer_frontier_ack(&peer_a, 6).unwrap();
        assert_eq!(
            barrier.record_peer_frontier_ack(&peer_a, 5),
            Err(BlobGcBarrierError::PeerEpochRegression {
                peer: peer_a,
                current: 6,
                reported: 5
            })
        );

        // peer_b lagging -> retained past grace window.
        let mid_plan = plan_blob_gc_sweep(&store, &barrier, 5_000).unwrap();
        assert_eq!(mid_plan.collectible.len(), 0);
        assert!(
            mid_plan.retained[0]
                .reasons
                .contains(&PinHoldReason::UnacknowledgedReplicaFrontier)
        );

        // peer_b catches up -> plan marks b1 collectible.
        barrier.record_peer_frontier_ack(&peer_b, 5).unwrap();
        let ready_plan = plan_blob_gc_sweep(&store, &barrier, 1_100).unwrap();
        assert_eq!(ready_plan.collectible.len(), 1);

        // Racing explicit pin invalidates stale plan via barrier_epoch.
        barrier.add_explicit_pin(b1, "emergency-hold").unwrap();
        assert!(matches!(
            execute_planned_blob_gc_sweep(&store, &mut barrier, &ready_plan),
            Err(BlobGcError::StaleSweepPlan { .. })
        ));
        assert!(barrier.remove_explicit_pin(b1, "emergency-hold"));

        // Racing storage-layer pin invalidates plan via ConcurrentStoreChange.
        let fresh_plan = plan_blob_gc_sweep(&store, &barrier, 1_100).unwrap();
        store.pins.borrow_mut().push(BlobGcPin {
            blob_id: b1,
            reason: PinHoldReason::ExplicitPin,
            holder: "store-race-pin".to_owned(),
            required_epoch: None,
            hold_until_mono_ms: None,
        });
        assert!(matches!(
            execute_planned_blob_gc_sweep(&store, &mut barrier, &fresh_plan),
            Err(BlobGcError::ConcurrentStoreChange { blob_id }) if blob_id == b1
        ));
        store.pins.borrow_mut().clear();

        // Clean execution deletes b1 and frees 64 bytes.
        let report = execute_blob_gc_sweep(&store, &mut barrier, 1_100).unwrap();
        assert_eq!(report.collected_blobs, vec![b1]);
        assert_eq!(report.objects_collected, 1);
        assert_eq!(report.payloads_deleted, 1);
        assert_eq!(report.bytes_collected, 64);
        assert_eq!(report.retained_count, 0);
    }

    #[test]
    fn shared_content_dedup_is_preserved_across_gc_sweep() {
        let store = MockBlobStorage::default();
        let b1 = BlobObjectId::from_bytes([1u8; 32]);
        let b2 = BlobObjectId::from_bytes([2u8; 32]);
        let shared = [0xEE; 32];
        store.insert(b1, shared, vec![9u8; 512]);
        store.insert(b2, shared, vec![9u8; 512]);

        let mut barrier = PartitionGcBarrier::solo(50);
        barrier.add_live_reference(b2, "live-sibling").unwrap();
        barrier.tombstone_blob(b1, 100, 1).unwrap();

        let plan = plan_blob_gc_sweep(&store, &barrier, 200).unwrap();
        assert_eq!(plan.collectible.len(), 1);
        assert_eq!(plan.estimated_bytes_reclaimable, 0);

        let report = execute_planned_blob_gc_sweep(&store, &mut barrier, &plan).unwrap();
        assert_eq!(report.objects_collected, 1);
        assert_eq!(report.payloads_deleted, 0);
        assert_eq!(report.bytes_collected, 0);
        assert!(store.payloads.borrow().contains_key(&shared));
    }

    #[test]
    fn lagging_peer_with_stale_ack_epoch_blocks_collection() {
        let store = MockBlobStorage::default();
        let b1 = BlobObjectId::from_bytes([31u8; 32]);
        store.insert(b1, [0x31; 32], vec![5u8; 128]);

        let peer_a = PeerReplicaId::new("host-a").unwrap();
        let peer_b = PeerReplicaId::new("host-b").unwrap();
        let mut barrier = PartitionGcBarrier::new(50, [peer_a.clone(), peer_b.clone()]);
        barrier.tombstone_blob(b1, 100, 5).unwrap();

        // peer_a caught up (5 >= 5), peer_b has Some(4) < retraction_epoch 5 (kills M3b).
        barrier.record_peer_frontier_ack(&peer_a, 5).unwrap();
        barrier.record_peer_frontier_ack(&peer_b, 4).unwrap();

        let lagging_plan = plan_blob_gc_sweep(&store, &barrier, 50_000).unwrap();
        assert_eq!(lagging_plan.collectible.len(), 0);
        assert_eq!(lagging_plan.retained.len(), 1);
        let ret = &lagging_plan.retained[0];
        assert!(
            ret.reasons
                .contains(&PinHoldReason::UnacknowledgedReplicaFrontier)
        );
        assert!(ret.pins.iter().any(|p| {
            p.reason == PinHoldReason::UnacknowledgedReplicaFrontier
                && p.holder == "host-b"
                && p.required_epoch == Some(5)
        }));

        // Advancing peer_b to 5 releases the hold and allows collection.
        barrier.record_peer_frontier_ack(&peer_b, 5).unwrap();
        let healed_plan = plan_blob_gc_sweep(&store, &barrier, 50_000).unwrap();
        assert_eq!(healed_plan.collectible.len(), 1);
        assert_eq!(healed_plan.collectible[0].blob_id, b1);
    }

    #[test]
    fn resurrection_via_live_reference_clears_tombstone() {
        let store = MockBlobStorage::default();
        let b1 = BlobObjectId::from_bytes([32u8; 32]);
        store.insert(b1, [0x32; 32], vec![6u8; 96]);

        let mut barrier = PartitionGcBarrier::solo(50);
        barrier.tombstone_blob(b1, 100, 1).unwrap();
        barrier.add_live_reference(b1, "resurrected-edge").unwrap();
        assert!(barrier.remove_live_reference(b1, "resurrected-edge"));

        // Tombstone must have been cleared by resurrection -> retained as "untombstoned" (kills M5).
        let plan = plan_blob_gc_sweep(&store, &barrier, 100_000).unwrap();
        assert_eq!(plan.collectible.len(), 0);
        assert_eq!(plan.retained.len(), 1);
        let ret = &plan.retained[0];
        assert!(ret.reasons.contains(&PinHoldReason::TombstoneGraceWindow));
        assert!(
            ret.pins
                .iter()
                .any(|p| p.reason == PinHoldReason::TombstoneGraceWindow
                    && p.holder == "untombstoned")
        );
    }

    #[test]
    fn standalone_barrier_active_migration_target_and_pending_lineage_pins() {
        let store = MockBlobStorage::default();
        let mig_src = BlobObjectId::from_bytes([41u8; 32]);
        let mig_dst = BlobObjectId::from_bytes([42u8; 32]);
        let lin_src = BlobObjectId::from_bytes([43u8; 32]);
        let lin_dst = BlobObjectId::from_bytes([44u8; 32]);
        store.insert(mig_src, [0x41; 32], vec![1u8; 32]);
        store.insert(mig_dst, [0x42; 32], vec![2u8; 32]);
        store.insert(lin_src, [0x43; 32], vec![3u8; 32]);
        store.insert(lin_dst, [0x44; 32], vec![4u8; 32]);

        let mut barrier = PartitionGcBarrier::solo(0);
        for id in [mig_src, mig_dst, lin_src, lin_dst] {
            barrier.tombstone_blob(id, 10, 1).unwrap();
        }

        // Active migration pin protects BOTH source and target (kills M7).
        barrier
            .pin_active_migration("m1", mig_src, Some(mig_dst), 1)
            .unwrap();
        // Pending lineage pin protects BOTH source and target (kills M8).
        barrier
            .pin_pending_lineage("l1", lin_src, Some(lin_dst), 1)
            .unwrap();

        let held = plan_blob_gc_sweep(&store, &barrier, 10_000).unwrap();
        assert_eq!(held.collectible.len(), 0);
        assert_eq!(held.retained.len(), 4);
        for id in [mig_src, mig_dst] {
            let entry = held.retained.iter().find(|r| r.blob_id == id).unwrap();
            assert!(entry.reasons.contains(&PinHoldReason::ActiveMigration));
        }
        for id in [lin_src, lin_dst] {
            let entry = held.retained.iter().find(|r| r.blob_id == id).unwrap();
            assert!(
                entry
                    .reasons
                    .contains(&PinHoldReason::LineageSuccessorPending)
            );
        }

        // Releasing both pins allows clean collection of all 4 blobs.
        assert!(barrier.release_active_migration("m1"));
        assert!(barrier.clear_pending_lineage("l1"));
        let report = execute_blob_gc_sweep(&store, &mut barrier, 10_000).unwrap();
        assert_eq!(report.objects_collected, 4);
        assert_eq!(report.payloads_deleted, 4);
        assert_eq!(report.bytes_collected, 128);
    }

    #[test]
    fn reference_index_and_gc_plan_observability_helpers() {
        let mut index = ReferenceIndex::new();
        assert!(index.is_empty());
        assert_eq!(index.tombstoned_count(), 0);
        assert_eq!(index.total_bytes(), 0);

        let policy = RetentionPolicy::new(0, 10);
        let empty_plan = index.plan(&policy, 0);
        assert!(empty_plan.is_empty());
        assert_eq!(empty_plan.collectable_count(), 0);
        assert_eq!(empty_plan.kept_count(), 0);

        let obj_a = [1u8; 32];
        let obj_b = [2u8; 32];
        let ref_a = [10u8; 32];
        let ref_b = [20u8; 32];
        index.add_reference(obj_a, ref_a, 256, 1);
        index.add_reference(obj_b, ref_b, 512, 1);
        assert!(!index.is_empty());
        assert_eq!(index.total_bytes(), 768);
        assert_eq!(index.tombstoned_count(), 0);

        assert!(index.remove_reference(&obj_a, &ref_a));
        index.tombstone(&obj_a, 10).unwrap();
        assert_eq!(index.tombstoned_count(), 1);

        let plan = index.plan(&policy, 25);
        assert!(!plan.is_empty());
        assert_eq!(plan.collectable_count(), 1);
        assert_eq!(plan.kept_count(), 1);
        assert_eq!(plan.collectable(), vec![obj_a]);
    }
}
