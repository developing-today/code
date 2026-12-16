//! Release identity and post-commit downgrade planning (#22172,
//! IDEA-0115; research: `pkgs/id/book/research/lifecycle.md`,
//! "Proposed normal entrypoint" and "Oracle — transactional version
//! change").
//!
//! [`super::upgrade_program`] already makes an upgrade transactional:
//! it migrates a probe copy and commits only after an exact round
//! trip, so a failed upgrade leaves release A untouched. This module
//! covers the two questions that contract leaves open.
//!
//! **What is a new release.** A release is identified by its publisher
//! and content hash. The display version is a label: a new content hash
//! at an existing display version is a new artifact, and a release from
//! another publisher never inherits the old publisher's trust. See
//! [`classify_release_change`].
//!
//! **How to go back after B accepted input.** Returning from B to A is
//! not a pointer change once B has accepted input after activation:
//! A cannot read B's state, and a blind switch would strand the new
//! data. [`plan_downgrade`] picks the one safe path that exists, in
//! this order, or refuses:
//!
//! 1. No input since activation and A's checkpoint was retained:
//!    restore that checkpoint exactly; nothing is lost.
//! 2. B provides a reverse migration to A's format: migrate the current
//!    state back, carrying the edits B accepted.
//! 3. A's checkpoint was retained: restore it and keep every journal
//!    entry B accepted on an explicit, visible branch.
//! 4. Otherwise refuse, and say how many entries would be stranded.
//!
//! The planner only decides. Executing a plan (the probe, the restore,
//! the branch record) runs through the same probe-then-commit path as
//! an upgrade.

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// A release's identity: who published it and the exact bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseId {
    /// Publisher key or identity that signed the bundle.
    pub publisher: String,
    /// Hash of the bundle content. This, with the publisher, is the identity.
    pub content_hash: String,
    /// Human display version. A label only; it identifies nothing.
    pub display_version: String,
}

/// How a proposed release relates to the active one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReleaseChange {
    /// Same publisher and content: re-delivery of the active release.
    SameArtifact,
    /// Same publisher, new content, same display version: a new artifact
    /// that must be shown as one, not as a no-op.
    NewArtifactSameVersion,
    /// Same publisher, new content and new display version.
    NewVersion,
    /// Another publisher: trust must be resolved afresh, never inherited.
    PublisherChanged,
}

/// Classify a proposed release against the active one.
#[must_use]
pub fn classify_release_change(active: &ReleaseId, proposed: &ReleaseId) -> ReleaseChange {
    if active.publisher != proposed.publisher {
        ReleaseChange::PublisherChanged
    } else if active.content_hash == proposed.content_hash {
        ReleaseChange::SameArtifact
    } else if active.display_version == proposed.display_version {
        ReleaseChange::NewArtifactSameVersion
    } else {
        ReleaseChange::NewVersion
    }
}

/// The record a successful activation leaves behind.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActivationRecord {
    /// The release now active.
    pub active: ReleaseId,
    /// The release it replaced, if any.
    pub prior: Option<ReleaseId>,
    /// Journal sequence at which the activation was recorded.
    pub activated_at_seq: u64,
    /// Whether the prior release's checkpoint at `activated_at_seq` was retained.
    pub prior_checkpoint_retained: bool,
}

/// One safe way back to the prior release.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum DowngradePlan {
    /// No input since activation: restore the retained checkpoint exactly.
    RestoreCheckpoint {
        /// Sequence of the retained checkpoint.
        checkpoint_seq: u64,
    },
    /// Run the active release's reverse migration on the current state.
    ReverseMigrate {
        /// Journal entries accepted since activation that the migration carries.
        carried_entries: u64,
    },
    /// Restore the retained checkpoint and keep later entries on a branch.
    RestoreCheckpointAndBranch {
        /// Sequence of the retained checkpoint.
        checkpoint_seq: u64,
        /// First journal sequence kept on the branch.
        branch_first_seq: u64,
        /// Last journal sequence kept on the branch.
        branch_last_seq: u64,
    },
}

/// Why no downgrade plan exists. Nothing changes on refusal.
#[derive(Clone, Debug, PartialEq, Eq, Error, Serialize, Deserialize)]
pub enum DowngradeRefusal {
    /// The active release has no prior release to return to.
    #[error("the active release has no prior release")]
    NoPrior,
    /// The target is not the exact prior release (publisher and content).
    #[error("the target is not the release this activation replaced")]
    NotPriorRelease,
    /// The journal is behind the activation record.
    #[error("journal sequence {current} is before the activation at {activated}")]
    JournalBehindActivation {
        /// Current journal sequence.
        current: u64,
        /// Sequence of the activation.
        activated: u64,
    },
    /// No reverse migration and no retained checkpoint.
    #[error("no reverse migration or retained checkpoint; {stranded} entries would be stranded")]
    NoSafePath {
        /// Entries accepted since activation that a pointer change would strand.
        stranded: u64,
    },
}

/// Plan a return from the active release to `target` at journal `current_seq`.
///
/// `reverse_migration` says whether the active release provides a
/// migration from its state format back to the target's.
pub fn plan_downgrade(
    record: &ActivationRecord,
    target: &ReleaseId,
    current_seq: u64,
    reverse_migration: bool,
) -> Result<DowngradePlan, DowngradeRefusal> {
    let prior = record.prior.as_ref().ok_or(DowngradeRefusal::NoPrior)?;
    if classify_release_change(prior, target) != ReleaseChange::SameArtifact {
        return Err(DowngradeRefusal::NotPriorRelease);
    }
    let since = current_seq.checked_sub(record.activated_at_seq).ok_or(
        DowngradeRefusal::JournalBehindActivation {
            current: current_seq,
            activated: record.activated_at_seq,
        },
    )?;
    if since == 0 && record.prior_checkpoint_retained {
        return Ok(DowngradePlan::RestoreCheckpoint {
            checkpoint_seq: record.activated_at_seq,
        });
    }
    if reverse_migration {
        return Ok(DowngradePlan::ReverseMigrate {
            carried_entries: since,
        });
    }
    if record.prior_checkpoint_retained {
        return Ok(DowngradePlan::RestoreCheckpointAndBranch {
            checkpoint_seq: record.activated_at_seq,
            branch_first_seq: record.activated_at_seq + 1,
            branch_last_seq: current_seq,
        });
    }
    Err(DowngradeRefusal::NoSafePath { stranded: since })
}

#[cfg(test)]
mod tests {
    use super::{
        ActivationRecord, DowngradePlan, DowngradeRefusal, ReleaseChange, ReleaseId,
        classify_release_change, plan_downgrade,
    };

    fn release(publisher: &str, hash: &str, version: &str) -> ReleaseId {
        ReleaseId {
            publisher: publisher.to_owned(),
            content_hash: hash.to_owned(),
            display_version: version.to_owned(),
        }
    }

    fn record(retained: bool) -> ActivationRecord {
        ActivationRecord {
            active: release("pub", "hash-b", "2.0"),
            prior: Some(release("pub", "hash-a", "1.0")),
            activated_at_seq: 40,
            prior_checkpoint_retained: retained,
        }
    }

    #[test]
    fn display_version_is_a_label_not_an_identity() {
        let a = release("pub", "hash-a", "1.0");
        assert_eq!(classify_release_change(&a, &a), ReleaseChange::SameArtifact);
        assert_eq!(
            classify_release_change(&a, &release("pub", "hash-a2", "1.0")),
            ReleaseChange::NewArtifactSameVersion
        );
        assert_eq!(
            classify_release_change(&a, &release("pub", "hash-b", "2.0")),
            ReleaseChange::NewVersion
        );
        // Same bytes and version from another publisher still changes trust.
        assert_eq!(
            classify_release_change(&a, &release("other", "hash-a", "1.0")),
            ReleaseChange::PublisherChanged
        );
    }

    #[test]
    fn no_input_since_activation_restores_the_checkpoint_exactly() {
        let target = release("pub", "hash-a", "1.0");
        assert_eq!(
            plan_downgrade(&record(true), &target, 40, true),
            Ok(DowngradePlan::RestoreCheckpoint { checkpoint_seq: 40 })
        );
    }

    #[test]
    fn accepted_input_prefers_a_reverse_migration_that_carries_it() {
        let target = release("pub", "hash-a", "1.0");
        assert_eq!(
            plan_downgrade(&record(true), &target, 47, true),
            Ok(DowngradePlan::ReverseMigrate { carried_entries: 7 })
        );
        assert_eq!(
            plan_downgrade(&record(false), &target, 40, true),
            Ok(DowngradePlan::ReverseMigrate { carried_entries: 0 })
        );
    }

    #[test]
    fn without_reverse_migration_later_entries_go_on_a_visible_branch() {
        let target = release("pub", "hash-a", "1.0");
        assert_eq!(
            plan_downgrade(&record(true), &target, 47, false),
            Ok(DowngradePlan::RestoreCheckpointAndBranch {
                checkpoint_seq: 40,
                branch_first_seq: 41,
                branch_last_seq: 47,
            })
        );
    }

    #[test]
    fn a_blind_pointer_change_that_would_strand_data_is_refused() {
        let target = release("pub", "hash-a", "1.0");
        assert_eq!(
            plan_downgrade(&record(false), &target, 47, false),
            Err(DowngradeRefusal::NoSafePath { stranded: 7 })
        );
        // Even with nothing to strand, no retained checkpoint and no
        // migration leaves no way to rebuild A's state.
        assert_eq!(
            plan_downgrade(&record(false), &target, 40, false),
            Err(DowngradeRefusal::NoSafePath { stranded: 0 })
        );
    }

    #[test]
    fn only_the_exact_prior_release_is_a_downgrade_target() {
        let same_label = release("pub", "hash-a-rebuilt", "1.0");
        let other_publisher = release("other", "hash-a", "1.0");
        for target in [&same_label, &other_publisher] {
            assert_eq!(
                plan_downgrade(&record(true), target, 47, true),
                Err(DowngradeRefusal::NotPriorRelease)
            );
        }
        let mut first = record(true);
        first.prior = None;
        assert_eq!(
            plan_downgrade(&first, &release("pub", "hash-a", "1.0"), 47, true),
            Err(DowngradeRefusal::NoPrior)
        );
        assert_eq!(
            plan_downgrade(&record(true), &release("pub", "hash-a", "1.0"), 39, true),
            Err(DowngradeRefusal::JournalBehindActivation {
                current: 39,
                activated: 40,
            })
        );
    }
}
