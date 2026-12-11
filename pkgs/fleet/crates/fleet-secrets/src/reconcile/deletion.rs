//! Authoritative deletion/move/resurrection classifier (REC-06,
//! step 6 of the fleet-reconciliation plan for #9159).
//!
//! Given one previously bound native item, what the current scan
//! saw at that native ID, the item's history lifecycle, and the
//! deletion evidence on hand, the classifier emits exactly one
//! [`Disposition`]. Its single job is to keep absence, errors and
//! ACL filtering from ever becoming deletion (acceptance
//! obligation P02, rows M08 and M10–M13, T05/T06, FI03/FI04/FI14).
//!
//! The deletion-authority predicate is narrow and typed. An item is
//! [`Disposition::ConfirmedDeleted`] only when **all** hold:
//!
//! - there is a prior native binding for it (a base), and its
//!   lifecycle is still live;
//! - the current lookup of that native ID answered completely
//!   (`Absent`), from a provider that is not degraded;
//! - and one piece of evidence names the exact same native ID, the
//!   same scope and the same scope epoch the binding was made in,
//!   and is either a native deletion event from a feed whose
//!   deletion authority is proven ([`FeedAuthority::Authoritative`])
//!   or an explicit [`ReviewedDeletion`] — a typed decision someone
//!   made, never a property inferred from a scan.
//!
//! What is never authority, however much of it there is: omission
//! from any number of complete-looking listings, a 404 lookup, the
//! same reader credential seen twice, an advisory feed, or evidence
//! from another scope or epoch. Those leave the item
//! [`Disposition::MissingUnverifiable`]: the base is held, nothing is
//! retired or tombstoned.
//!
//! Other branches:
//!
//! - An item seen in another scope **moved** (M11): the binding is
//!   preserved and the caller updates the mapping. A move is never a
//!   deletion.
//! - An item seen again after its lifecycle recorded a deletion is a
//!   **reappearance conflict** (M10): never a silent resurrection,
//!   never an undo of the retirement.
//! - A degraded provider stops every deletion branch (M12).
//! - An unsupported observation leaves the item untouched (M13).
//!
//! Pure: no provider calls, no ACL API, no storage, no physical
//! delete. Turning `ConfirmedDeleted` into mirrored history and a
//! guarded in-place retirement belongs to later steps.

pub use crate::model::{LogicalId, NativeBinding, NativeId, Observation, ScopeEpoch, ScopeId};

/// What the item's durable history says about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lifecycle {
    /// Bound and live.
    Live,
    /// A previous run confirmed the deletion; retirement may still
    /// be pending.
    ConfirmedDeleted,
    /// Mirrored history was verified and the item retired in place.
    Retired,
}

impl Lifecycle {
    fn records_deletion(self) -> bool {
        matches!(self, Lifecycle::ConfirmedDeleted | Lifecycle::Retired)
    }
}

/// The prior binding the classifier reasons about: one peer's
/// native item, the scope and scope epoch it was bound in, and its
/// history lifecycle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PriorBinding {
    pub logical_id: LogicalId,
    pub binding: NativeBinding,
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
    pub lifecycle: Lifecycle,
}

/// What the current scan saw at the bound native ID, when it saw
/// anything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ObservedItem {
    pub binding: NativeBinding,
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
}

/// Whether the provider was healthy for the whole scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderHealth {
    Healthy,
    /// Partial outages, throttling or errors during the scan: the
    /// run is incomplete and no deletion branch may proceed.
    Degraded,
}

/// Whether a provider's deletion feed is proven to report
/// deletions (and only deletions) for the scope. Only versioned
/// capability evidence makes a feed authoritative; every real
/// provider starts advisory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FeedAuthority {
    Authoritative,
    Advisory,
}

/// An explicit, reviewed deletion confirmation: a decision someone
/// made for exactly this item in exactly this scope and epoch,
/// recorded under its own decision ID.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewedDeletion {
    pub decision_id: String,
    pub logical_id: LogicalId,
    pub native_id: NativeId,
    pub scope_id: ScopeId,
    pub scope_epoch: ScopeEpoch,
}

/// One piece of deletion evidence. Only the last two can ever be
/// authority, and only when they match the binding exactly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeletionEvidence {
    /// The item was missing from a listing. `reader` names the
    /// credential that listed (a label, never a token);
    /// `complete_looking` records whether the listing claimed to be
    /// complete. Never authority (FI03).
    ListingOmission {
        reader: String,
        complete_looking: bool,
    },
    /// A lookup of the native ID answered not-found. An ACL shrink
    /// can hide behind it. Never authority (FI03).
    LookupNotFound { reader: String },
    /// A native deletion event from the provider's feed.
    NativeDeletionEvent {
        native_id: NativeId,
        scope_id: ScopeId,
        scope_epoch: ScopeEpoch,
        feed: FeedAuthority,
    },
    /// An explicit reviewed confirmation.
    Reviewed(ReviewedDeletion),
}

/// The authority a confirmed deletion rests on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeletionAuthority {
    NativeDeletionEvent,
    Reviewed { decision_id: String },
}

/// Why a missing item stays unverified (its base is held).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MissingReason {
    /// Absent, with omission/404 evidence or none: no authority.
    NoAuthority,
    /// The only deletion feed evidence was advisory.
    AdvisoryFeedOnly,
    /// Evidence named another native ID, scope or logical item.
    EvidenceMismatch,
    /// Evidence came from another scope epoch than the binding.
    ScopeEpochChanged,
    /// The lookup was filtered (401/403/ACL): not absence.
    Inaccessible,
    /// The lookup had no definitive answer.
    Unknown,
}

/// Why the classifier holds without a deletion decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HoldReason {
    /// The provider was degraded: deletion branches stop (M12).
    ProviderDegraded,
    /// The item is visible but deletion evidence claims otherwise.
    ContradictoryEvidence,
}

/// The classifier's decision for one prior binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disposition {
    /// Seen at its native ID in its bound scope.
    Present,
    /// Seen at its native ID in another scope: the binding stands
    /// and the caller updates the mapping (M11).
    Moved {
        scope_id: ScopeId,
        scope_epoch: ScopeEpoch,
    },
    /// Not seen and not proven deleted: hold the base, never retire
    /// or tombstone (T05).
    MissingUnverifiable(MissingReason),
    /// Proven deleted (T06): eligible for mirrored history and then
    /// guarded retirement, never a physical delete.
    ConfirmedDeleted(DeletionAuthority),
    /// History already records the deletion and the item is still
    /// gone: nothing new to decide.
    AlreadyDeleted,
    /// Seen again after history recorded its deletion: a
    /// new-generation conflict, never a silent resurrection (M10).
    ReappearanceConflict { recorded: Lifecycle },
    /// The provider cannot report this item: leave it untouched
    /// (M13).
    Untouched,
    /// No decision this run.
    Hold(HoldReason),
}

impl Disposition {
    /// Whether this disposition may feed the history-then-retire
    /// path. True only for a fresh, authoritative confirmation.
    pub fn permits_retirement(&self) -> bool {
        matches!(self, Disposition::ConfirmedDeleted(_))
    }
}

/// Everything the classifier reads for one prior binding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DeletionInput {
    pub prior: PriorBinding,
    pub health: ProviderHealth,
    /// The current scan's answer for the bound native ID.
    pub observation: Observation<ObservedItem>,
    pub evidence: Vec<DeletionEvidence>,
}

/// The authority, if any, that `evidence` grants for deleting
/// `prior` — or the most specific reason it grants none.
fn authority(
    prior: &PriorBinding,
    evidence: &[DeletionEvidence],
) -> Result<DeletionAuthority, MissingReason> {
    let mut reason = MissingReason::NoAuthority;
    let mut note = |r: MissingReason| {
        // Keep the most specific refusal: a mismatch or epoch change
        // says more than "no authority", an epoch change more than an
        // advisory feed.
        let rank = |r: MissingReason| match r {
            MissingReason::NoAuthority => 0,
            MissingReason::AdvisoryFeedOnly => 1,
            MissingReason::EvidenceMismatch => 2,
            MissingReason::ScopeEpochChanged => 3,
            MissingReason::Inaccessible | MissingReason::Unknown => 0,
        };
        if rank(r) > rank(reason) {
            reason = r;
        }
    };
    for item in evidence {
        match item {
            DeletionEvidence::ListingOmission { .. } | DeletionEvidence::LookupNotFound { .. } => {}
            DeletionEvidence::NativeDeletionEvent {
                native_id,
                scope_id,
                scope_epoch,
                feed,
            } => {
                if *native_id != prior.binding.native_id || *scope_id != prior.scope_id {
                    note(MissingReason::EvidenceMismatch);
                } else if *scope_epoch != prior.scope_epoch {
                    note(MissingReason::ScopeEpochChanged);
                } else if *feed == FeedAuthority::Advisory {
                    note(MissingReason::AdvisoryFeedOnly);
                } else {
                    return Ok(DeletionAuthority::NativeDeletionEvent);
                }
            }
            DeletionEvidence::Reviewed(review) => {
                if review.logical_id != prior.logical_id
                    || review.native_id != prior.binding.native_id
                    || review.scope_id != prior.scope_id
                {
                    note(MissingReason::EvidenceMismatch);
                } else if review.scope_epoch != prior.scope_epoch {
                    note(MissingReason::ScopeEpochChanged);
                } else {
                    return Ok(DeletionAuthority::Reviewed {
                        decision_id: review.decision_id.clone(),
                    });
                }
            }
        }
    }
    Err(reason)
}

fn claims_deletion(evidence: &[DeletionEvidence]) -> bool {
    evidence.iter().any(|e| {
        matches!(
            e,
            DeletionEvidence::NativeDeletionEvent { .. } | DeletionEvidence::Reviewed(_)
        )
    })
}

/// Classify one prior binding. Total and pure: every input maps to
/// exactly one disposition, and only the authority predicate above
/// reaches [`Disposition::ConfirmedDeleted`].
pub fn classify(input: &DeletionInput) -> Disposition {
    let prior = &input.prior;
    match &input.observation {
        Observation::Unsupported => Disposition::Untouched,
        Observation::Known(seen) if seen.binding.native_id != prior.binding.native_id => {
            // The scan's answer is for another item: the bound one was
            // not seen, and nothing here says it is gone.
            if prior.lifecycle.records_deletion() {
                Disposition::AlreadyDeleted
            } else {
                Disposition::MissingUnverifiable(MissingReason::EvidenceMismatch)
            }
        }
        Observation::Known(seen) => {
            if prior.lifecycle.records_deletion() {
                Disposition::ReappearanceConflict {
                    recorded: prior.lifecycle,
                }
            } else if seen.scope_id != prior.scope_id {
                Disposition::Moved {
                    scope_id: seen.scope_id.clone(),
                    scope_epoch: seen.scope_epoch,
                }
            } else if claims_deletion(&input.evidence) {
                Disposition::Hold(HoldReason::ContradictoryEvidence)
            } else {
                Disposition::Present
            }
        }
        Observation::Absent | Observation::Inaccessible | Observation::Unknown => {
            if prior.lifecycle.records_deletion() {
                return Disposition::AlreadyDeleted;
            }
            if input.health == ProviderHealth::Degraded {
                return Disposition::Hold(HoldReason::ProviderDegraded);
            }
            if input.observation == Observation::Absent {
                return match authority(prior, &input.evidence) {
                    Ok(found) => Disposition::ConfirmedDeleted(found),
                    Err(reason) => Disposition::MissingUnverifiable(reason),
                };
            }
            // Filtered or unanswered lookups never become absence; only an
            // explicit reviewed decision can stand in for what the scan
            // could not see, even when a native event is also on hand.
            let reviewed: Vec<DeletionEvidence> = input
                .evidence
                .iter()
                .filter(|e| matches!(e, DeletionEvidence::Reviewed(_)))
                .cloned()
                .collect();
            match authority(prior, &reviewed) {
                Ok(found) => Disposition::ConfirmedDeleted(found),
                Err(_) if input.observation == Observation::Inaccessible => {
                    Disposition::MissingUnverifiable(MissingReason::Inaccessible)
                }
                Err(_) => Disposition::MissingUnverifiable(MissingReason::Unknown),
            }
        }
    }
}

/// The lifecycle a binding carries into the next run after this
/// disposition. Only a confirmation advances it; reappearance stays
/// recorded as deleted until a reviewed new-generation decision
/// (outside this classifier) resolves the conflict.
pub fn next_lifecycle(current: Lifecycle, disposition: &Disposition) -> Lifecycle {
    match disposition {
        Disposition::ConfirmedDeleted(_) => Lifecycle::ConfirmedDeleted,
        _ => current,
    }
}
