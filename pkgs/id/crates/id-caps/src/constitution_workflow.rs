//! The constitution's two working mechanisms (#21495, IDEA-0554,
//! slice 3): the appeals workflow and the opt-in pre-approval queue.
//!
//! [`crate::constitution`] fixes who holds each power and carries the
//! community's parameters — how many appeal levels a decision may go
//! through, how long after a decision an appeal may be filed, whether
//! submissions wait in a pre-approval queue and how many distinct
//! reviewers must approve them — but it operates neither mechanism.
//! This module is the pure state machine for both:
//!
//! - An [`Appeal`] may be filed against a community content decision
//!   within the charter's appeal window. Each level either reverses
//!   the decision (terminal) or upholds it and escalates, until the
//!   charter's last level upholds it for good. An appeal can never
//!   become a route around the authority split: a host-operator
//!   decision is not appealable to the community, an invariant cannot
//!   be appealed at all, and reversing a decision only ever restores
//!   the state the community decision displaced — it exercises no
//!   power itself.
//! - A [`PreApprovalQueue`] holds submissions only when the charter
//!   opts in. With `pre_approval` off, a submission publishes
//!   immediately and the queue is bypassed honestly — it never
//!   pretends to have reviewed what it has not. With it on, a
//!   submission publishes only after the charter's number of
//!   *distinct* reviewers approve it; one reviewer's repeated
//!   approvals count once, and any reviewer may reject, which is
//!   terminal.
//!
//! This module performs no I/O; journaling appeal and queue events
//! and wiring them into a world's governance paths is a later slice
//! in `id-worlds`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::constitution::{Authority, Charter, ConstitutionError, Power};

/// A decision an [`Appeal`] may be filed against: the power it
/// exercised and when it was taken. Only community-authority powers
/// (content rules and their kin) produce appealable decisions.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppealedDecision {
    /// The power the decision exercised.
    pub power: Power,
    /// When the decision was taken, milliseconds.
    pub decided_at_ms: u64,
}

/// Where an [`Appeal`] stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum AppealStatus {
    /// Waiting at `level` for that level's decision.
    Open {
        /// The level now hearing the appeal (1-based).
        level: u8,
    },
    /// A level reversed the decision. Terminal.
    Reversed,
    /// The final level upheld the decision. Terminal.
    Upheld,
}

/// One appeal of one community decision, walking the charter's
/// levels. Created by [`Appeal::file`]; advanced by
/// [`Appeal::decide`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Appeal {
    decision: AppealedDecision,
    filed_at_ms: u64,
    status: AppealStatus,
}

/// Why an appeal could not be filed or decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AppealError {
    /// The charter in force is itself invalid.
    Charter(ConstitutionError),
    /// The decision's power is the host operator's; no world process
    /// appeals it.
    HostDecision,
    /// The decision's power is the world admin's; appeals hear
    /// community decisions, and an admin decision is answered by the
    /// admin's own acceptance path in `ratify`, not by appeal.
    AdminDecision,
    /// The decision's power is a platform invariant; nobody decides
    /// it, so there is nothing to appeal.
    InvariantDecision,
    /// The appeal was filed after the charter's appeal window closed
    /// (or before the decision existed).
    OutsideWindow,
    /// The appeal is already terminal.
    AlreadyClosed,
}

impl AppealError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Charter(_) => "charter",
            Self::HostDecision => "host_decision",
            Self::AdminDecision => "admin_decision",
            Self::InvariantDecision => "invariant_decision",
            Self::OutsideWindow => "outside_window",
            Self::AlreadyClosed => "already_closed",
        }
    }
}

impl fmt::Display for AppealError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Charter(e) => write!(f, "invalid charter: {e}"),
            Self::HostDecision => {
                f.write_str("a host-operator decision is not appealable to the community")
            }
            Self::AdminDecision => {
                f.write_str("a world-admin decision is not appealable; it follows the admin path")
            }
            Self::InvariantDecision => f.write_str("a platform invariant cannot be appealed"),
            Self::OutsideWindow => {
                f.write_str("the appeal was filed outside the charter's appeal window")
            }
            Self::AlreadyClosed => f.write_str("the appeal is already decided"),
        }
    }
}

impl std::error::Error for AppealError {}

impl Appeal {
    /// File an appeal of `decision` at `now_ms` under `charter`.
    ///
    /// # Errors
    ///
    /// The charter's own error if it is invalid;
    /// [`AppealError::HostDecision`], [`AppealError::AdminDecision`]
    /// or [`AppealError::InvariantDecision`] when the decision's
    /// power is not the community's; [`AppealError::OutsideWindow`]
    /// when `now_ms` is before the decision or past
    /// `decided_at_ms + charter.appeal_window_ms`.
    pub fn file(
        charter: &Charter,
        decision: AppealedDecision,
        now_ms: u64,
    ) -> Result<Self, AppealError> {
        charter.validate().map_err(AppealError::Charter)?;
        match decision.power.authority() {
            Authority::Community => {}
            Authority::HostOperator => return Err(AppealError::HostDecision),
            Authority::WorldAdmin => return Err(AppealError::AdminDecision),
            Authority::Invariant => return Err(AppealError::InvariantDecision),
        }
        let deadline = decision
            .decided_at_ms
            .saturating_add(charter.appeal_window_ms);
        if now_ms < decision.decided_at_ms || now_ms > deadline {
            return Err(AppealError::OutsideWindow);
        }
        Ok(Self {
            decision,
            filed_at_ms: now_ms,
            status: AppealStatus::Open { level: 1 },
        })
    }

    /// The decision under appeal.
    #[must_use]
    pub const fn decision(&self) -> AppealedDecision {
        self.decision
    }

    /// When the appeal was filed, milliseconds.
    #[must_use]
    pub const fn filed_at_ms(&self) -> u64 {
        self.filed_at_ms
    }

    /// Where the appeal stands.
    #[must_use]
    pub const fn status(&self) -> AppealStatus {
        self.status
    }

    /// Decide the current level under `charter`: `reverse` ends the
    /// appeal with the decision reversed; upholding escalates to the
    /// next level, or closes the appeal as upheld at the charter's
    /// last level. Returns the new status.
    ///
    /// # Errors
    ///
    /// The charter's own error if it is invalid, or
    /// [`AppealError::AlreadyClosed`] when the appeal is terminal.
    pub fn decide(
        &mut self,
        charter: &Charter,
        reverse: bool,
    ) -> Result<AppealStatus, AppealError> {
        charter.validate().map_err(AppealError::Charter)?;
        let AppealStatus::Open { level } = self.status else {
            return Err(AppealError::AlreadyClosed);
        };
        self.status = if reverse {
            AppealStatus::Reversed
        } else if level >= charter.appeal_levels {
            AppealStatus::Upheld
        } else {
            AppealStatus::Open { level: level + 1 }
        };
        Ok(self.status)
    }
}

/// Where a submission to a [`PreApprovalQueue`] stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueState {
    /// Published without review: the charter does not opt into
    /// pre-approval, so nothing was reviewed and nothing claims
    /// otherwise.
    PublishedDirectly,
    /// Waiting for further distinct reviewers.
    Queued {
        /// Distinct reviewers who have approved so far.
        approvals: u8,
        /// Distinct reviewers the charter requires.
        required: u8,
    },
    /// Approved by the required distinct reviewers; published.
    Published,
    /// Rejected by a reviewer. Terminal.
    Rejected,
}

/// One queued submission and the distinct reviewers who approved it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Submission {
    approvals: BTreeSet<String>,
    state: QueueState,
}

/// The opt-in pre-approval queue over submission ids.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreApprovalQueue {
    submissions: BTreeMap<u64, Submission>,
}

/// Why a queue operation was refused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueueError {
    /// The charter in force is itself invalid.
    Charter(ConstitutionError),
    /// The submission id is already in the queue.
    DuplicateSubmission,
    /// No submission with this id is in the queue.
    UnknownSubmission,
    /// The submission is already terminal (published or rejected),
    /// or was published directly and never queued.
    NotQueued,
    /// The reviewer name is empty.
    EmptyReviewer,
}

impl QueueError {
    /// A stable failure class name.
    #[must_use]
    pub const fn class(&self) -> &'static str {
        match self {
            Self::Charter(_) => "charter",
            Self::DuplicateSubmission => "duplicate_submission",
            Self::UnknownSubmission => "unknown_submission",
            Self::NotQueued => "not_queued",
            Self::EmptyReviewer => "empty_reviewer",
        }
    }
}

impl fmt::Display for QueueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Charter(e) => write!(f, "invalid charter: {e}"),
            Self::DuplicateSubmission => f.write_str("the submission is already in the queue"),
            Self::UnknownSubmission => f.write_str("no such submission in the queue"),
            Self::NotQueued => f.write_str("the submission is not waiting in the queue"),
            Self::EmptyReviewer => f.write_str("a reviewer name must not be empty"),
        }
    }
}

impl std::error::Error for QueueError {}

impl PreApprovalQueue {
    /// An empty queue.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Submit `id` under `charter`. With pre-approval off the
    /// submission publishes directly; with it on, it queues for the
    /// charter's required distinct reviewers. Returns its state.
    ///
    /// # Errors
    ///
    /// The charter's own error if it is invalid, or
    /// [`QueueError::DuplicateSubmission`] if `id` is already known.
    pub fn submit(&mut self, charter: &Charter, id: u64) -> Result<QueueState, QueueError> {
        charter.validate().map_err(QueueError::Charter)?;
        if self.submissions.contains_key(&id) {
            return Err(QueueError::DuplicateSubmission);
        }
        let state = if charter.pre_approval {
            QueueState::Queued {
                approvals: 0,
                required: charter.pre_approval_reviewers,
            }
        } else {
            QueueState::PublishedDirectly
        };
        self.submissions.insert(
            id,
            Submission {
                approvals: BTreeSet::new(),
                state,
            },
        );
        Ok(state)
    }

    /// Record `reviewer`'s approval of submission `id` under
    /// `charter`. A repeat approval by the same reviewer changes
    /// nothing. Returns the submission's new state, which is
    /// [`QueueState::Published`] once the charter's distinct-reviewer
    /// count is met.
    ///
    /// # Errors
    ///
    /// The charter's own error if it is invalid;
    /// [`QueueError::UnknownSubmission`], [`QueueError::NotQueued`]
    /// or [`QueueError::EmptyReviewer`] as applicable.
    pub fn approve(
        &mut self,
        charter: &Charter,
        id: u64,
        reviewer: &str,
    ) -> Result<QueueState, QueueError> {
        charter.validate().map_err(QueueError::Charter)?;
        if reviewer.is_empty() {
            return Err(QueueError::EmptyReviewer);
        }
        let submission = self
            .submissions
            .get_mut(&id)
            .ok_or(QueueError::UnknownSubmission)?;
        let QueueState::Queued { required, .. } = submission.state else {
            return Err(QueueError::NotQueued);
        };
        submission.approvals.insert(reviewer.to_owned());
        // The count is bounded by the charter's reviewer cap, so the
        // cast cannot lose a distinct reviewer.
        #[allow(clippy::cast_possible_truncation)]
        let approvals = submission.approvals.len() as u8;
        submission.state = if approvals >= required {
            QueueState::Published
        } else {
            QueueState::Queued {
                approvals,
                required,
            }
        };
        Ok(submission.state)
    }

    /// Record `reviewer`'s rejection of submission `id`. Rejection is
    /// terminal: a rejected submission is never published from this
    /// queue.
    ///
    /// # Errors
    ///
    /// [`QueueError::UnknownSubmission`], [`QueueError::NotQueued`]
    /// or [`QueueError::EmptyReviewer`] as applicable.
    pub fn reject(&mut self, id: u64, reviewer: &str) -> Result<QueueState, QueueError> {
        if reviewer.is_empty() {
            return Err(QueueError::EmptyReviewer);
        }
        let submission = self
            .submissions
            .get_mut(&id)
            .ok_or(QueueError::UnknownSubmission)?;
        if !matches!(submission.state, QueueState::Queued { .. }) {
            return Err(QueueError::NotQueued);
        }
        submission.state = QueueState::Rejected;
        Ok(submission.state)
    }

    /// The state of submission `id`, if it was ever submitted.
    #[must_use]
    pub fn state(&self, id: u64) -> Option<QueueState> {
        self.submissions.get(&id).map(|s| s.state)
    }

    /// Whether submission `id` is published (directly or by review).
    #[must_use]
    pub fn is_published(&self, id: u64) -> bool {
        matches!(
            self.state(id),
            Some(QueueState::PublishedDirectly | QueueState::Published)
        )
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
mod tests {
    use super::*;

    fn charter() -> Charter {
        Charter::default()
    }

    fn content_decision() -> AppealedDecision {
        AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms: 1_000,
        }
    }

    #[test]
    fn appeal_within_window_opens_at_level_one() {
        let appeal = Appeal::file(&charter(), content_decision(), 2_000).unwrap();
        assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
        assert_eq!(appeal.filed_at_ms(), 2_000);
    }

    #[test]
    fn appeal_after_window_or_before_decision_is_refused() {
        let c = charter();
        let late = 1_000 + c.appeal_window_ms + 1;
        assert_eq!(
            Appeal::file(&c, content_decision(), late)
                .unwrap_err()
                .class(),
            "outside_window"
        );
        assert_eq!(
            Appeal::file(&c, content_decision(), 999)
                .unwrap_err()
                .class(),
            "outside_window"
        );
        // The last instant of the window still files.
        assert!(Appeal::file(&c, content_decision(), 1_000 + c.appeal_window_ms).is_ok());
    }

    #[test]
    fn host_admin_and_invariant_decisions_are_not_appealable() {
        let c = charter();
        for (power, class) in [
            (Power::RunWorld, "host_decision"),
            (Power::ServingPolicy, "host_decision"),
            (Power::RevokeParticipant, "admin_decision"),
            (Power::Attribution, "invariant_decision"),
            (Power::RewriteLog, "invariant_decision"),
        ] {
            let decision = AppealedDecision {
                power,
                decided_at_ms: 0,
            };
            assert_eq!(
                Appeal::file(&c, decision, 0).unwrap_err().class(),
                class,
                "{power:?}"
            );
        }
    }

    #[test]
    fn uphold_escalates_and_final_level_upholds_for_good() {
        let c = charter(); // two appeal levels by default
        let mut appeal = Appeal::file(&c, content_decision(), 1_000).unwrap();
        assert_eq!(
            appeal.decide(&c, false).unwrap(),
            AppealStatus::Open { level: 2 }
        );
        assert_eq!(appeal.decide(&c, false).unwrap(), AppealStatus::Upheld);
        assert_eq!(
            appeal.decide(&c, true).unwrap_err().class(),
            "already_closed"
        );
    }

    #[test]
    fn reversal_at_any_level_is_terminal() {
        let c = charter();
        let mut appeal = Appeal::file(&c, content_decision(), 1_000).unwrap();
        assert_eq!(appeal.decide(&c, true).unwrap(), AppealStatus::Reversed);
        assert_eq!(
            appeal.decide(&c, false).unwrap_err().class(),
            "already_closed"
        );
    }

    #[test]
    fn single_level_charter_upholds_at_once() {
        let mut c = charter();
        c.appeal_levels = 1;
        let mut appeal = Appeal::file(&c, content_decision(), 1_000).unwrap();
        assert_eq!(appeal.decide(&c, false).unwrap(), AppealStatus::Upheld);
    }

    #[test]
    fn queue_off_publishes_directly_and_never_queues() {
        let c = charter(); // pre_approval off by default
        let mut queue = PreApprovalQueue::new();
        assert_eq!(queue.submit(&c, 7).unwrap(), QueueState::PublishedDirectly);
        assert!(queue.is_published(7));
        assert_eq!(
            queue.approve(&c, 7, "mod-a").unwrap_err().class(),
            "not_queued"
        );
    }

    #[test]
    fn queue_on_needs_distinct_reviewers() {
        let mut c = charter();
        c.pre_approval = true;
        c.pre_approval_reviewers = 2;
        let mut queue = PreApprovalQueue::new();
        assert_eq!(
            queue.submit(&c, 9).unwrap(),
            QueueState::Queued {
                approvals: 0,
                required: 2
            }
        );
        assert!(!queue.is_published(9));
        // The same reviewer twice is still one approval.
        assert_eq!(
            queue.approve(&c, 9, "mod-a").unwrap(),
            QueueState::Queued {
                approvals: 1,
                required: 2
            }
        );
        assert_eq!(
            queue.approve(&c, 9, "mod-a").unwrap(),
            QueueState::Queued {
                approvals: 1,
                required: 2
            }
        );
        assert_eq!(
            queue.approve(&c, 9, "mod-b").unwrap(),
            QueueState::Published
        );
        assert!(queue.is_published(9));
    }

    #[test]
    fn rejection_is_terminal_and_duplicates_refused() {
        let mut c = charter();
        c.pre_approval = true;
        let mut queue = PreApprovalQueue::new();
        queue.submit(&c, 3).unwrap();
        assert_eq!(
            queue.submit(&c, 3).unwrap_err().class(),
            "duplicate_submission"
        );
        assert_eq!(queue.reject(3, "mod-a").unwrap(), QueueState::Rejected);
        assert!(!queue.is_published(3));
        assert_eq!(
            queue.approve(&c, 3, "mod-b").unwrap_err().class(),
            "not_queued"
        );
        assert_eq!(
            queue.approve(&c, 404, "mod-b").unwrap_err().class(),
            "unknown_submission"
        );
        queue.submit(&c, 4).unwrap();
        assert_eq!(queue.reject(4, "").unwrap_err().class(), "empty_reviewer");
        assert_eq!(
            queue.approve(&c, 4, "").unwrap_err().class(),
            "empty_reviewer"
        );
    }

    #[test]
    fn serde_rejects_unknown_fields_on_workflow_records() {
        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms: 1_000,
        };
        let mut dec_val = serde_json::to_value(decision).unwrap();
        dec_val
            .as_object_mut()
            .unwrap()
            .insert("smuggled".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<AppealedDecision>(dec_val).is_err());

        let status = AppealStatus::Open { level: 1 };
        let mut status_val = serde_json::to_value(status).unwrap();
        status_val
            .get_mut("open")
            .unwrap()
            .as_object_mut()
            .unwrap()
            .insert("extra".to_owned(), serde_json::json!(1));
        assert!(serde_json::from_value::<AppealStatus>(status_val).is_err());

        let c = charter();
        let appeal = Appeal::file(&c, decision, 2_000).unwrap();
        let mut appeal_val = serde_json::to_value(&appeal).unwrap();
        appeal_val
            .as_object_mut()
            .unwrap()
            .insert("bypass".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<Appeal>(appeal_val).is_err());

        let mut c_queue = charter();
        c_queue.pre_approval = true;
        let mut queue = PreApprovalQueue::new();
        queue.submit(&c_queue, 7).unwrap();
        let mut queue_val = serde_json::to_value(&queue).unwrap();
        queue_val
            .as_object_mut()
            .unwrap()
            .insert("extra_queue_field".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<PreApprovalQueue>(queue_val).is_err());

        let mut queue_sub_val = serde_json::to_value(&queue).unwrap();
        queue_sub_val["submissions"]["7"]
            .as_object_mut()
            .unwrap()
            .insert("smuggled_approval".to_owned(), serde_json::json!(true));
        assert!(serde_json::from_value::<PreApprovalQueue>(queue_sub_val).is_err());
    }
}
