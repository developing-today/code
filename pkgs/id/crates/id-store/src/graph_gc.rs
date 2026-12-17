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

/// The fence a planned GC step must present to execute: the
/// reference-index generation and the deletion generation observed
/// when the plan was made. Execution compare-and-swaps this pair
/// against the index's current pair.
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
    let mut out = String::with_capacity(64);
    for byte in id {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// The fenced reference index: every known shared object, its live
/// references, its retention pin and its tombstone, under two
/// generation counters. Cloning the index models a restart reloading
/// the persisted state: generations and tombstones survive, so a fence
/// taken before the restart is judged against the same counters after
/// it.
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
    pub fn fence(&self) -> Fence {
        Fence {
            index_generation: self.index_generation,
            deletion_generation: self.deletion_generation,
        }
    }

    /// Number of objects known to the index.
    pub fn object_count(&self) -> usize {
        self.objects.len()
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
