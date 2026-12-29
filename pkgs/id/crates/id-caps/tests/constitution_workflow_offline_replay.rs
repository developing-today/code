//! Defensive offline-replay verification tests for `id_caps::constitution_workflow`.
//!
//! Threat model (Refs #21495):
//! - Appeals filed outside `[decided_at_ms, decided_at_ms + appeal_window_ms]`
//!   or against non-community authorities (host operator, world admin, or
//!   platform invariants) must fail closed.
//! - Replaying decisions on terminal appeals (`Reversed` or `Upheld`) must
//!   return `AppealError::AlreadyClosed` without mutating state.
//! - Replaying duplicate reviewer approvals in `PreApprovalQueue` must never
//!   inflate the distinct-reviewer count, and terminal/directly-published
//!   submissions must refuse subsequent approvals or rejections.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::constitution::{Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};

fn default_charter() -> Charter {
    Charter::default()
}

fn community_decision(decided_at_ms: u64) -> AppealedDecision {
    AppealedDecision {
        power: Power::ContentRules,
        decided_at_ms,
    }
}

#[test]
fn appeal_window_exact_boundaries_and_u64_max_saturation() {
    let charter = default_charter();
    let d = community_decision(10_000);
    let end = 10_000 + charter.appeal_window_ms;

    // Before decision and 1 ms after window close both fail with OutsideWindow.
    assert_eq!(
        Appeal::file(&charter, d, 9_999),
        Err(AppealError::OutsideWindow)
    );
    assert_eq!(
        Appeal::file(&charter, d, end + 1),
        Err(AppealError::OutsideWindow)
    );

    // Exact start and exact end both succeed.
    let at_start = Appeal::file(&charter, d, 10_000).unwrap();
    assert_eq!(at_start.status(), AppealStatus::Open { level: 1 });
    let at_end = Appeal::file(&charter, d, end).unwrap();
    assert_eq!(at_end.filed_at_ms(), end);

    // Near u64::MAX, deadline saturates cleanly without wrapping around.
    let late_decision = community_decision(u64::MAX - 5);
    assert!(Appeal::file(&charter, late_decision, u64::MAX).is_ok());
    assert_eq!(
        Appeal::file(&charter, late_decision, u64::MAX - 6),
        Err(AppealError::OutsideWindow)
    );
}

#[test]
fn non_community_authorities_cannot_be_appealed() {
    let charter = default_charter();
    assert_eq!(
        Appeal::file(
            &charter,
            AppealedDecision {
                power: Power::RunWorld,
                decided_at_ms: 100,
            },
            100,
        ),
        Err(AppealError::HostDecision)
    );
    assert_eq!(
        Appeal::file(
            &charter,
            AppealedDecision {
                power: Power::RevokeParticipant,
                decided_at_ms: 100,
            },
            100,
        ),
        Err(AppealError::AdminDecision)
    );
    assert_eq!(
        Appeal::file(
            &charter,
            AppealedDecision {
                power: Power::Attribution,
                decided_at_ms: 100,
            },
            100,
        ),
        Err(AppealError::InvariantDecision)
    );
}

#[test]
fn terminal_appeal_states_refuse_replayed_decisions() {
    let mut charter = default_charter();
    charter.appeal_levels = 2;

    // Reversal at level 1 is terminal; replaying uphold or reverse fails.
    let mut a1 = Appeal::file(&charter, community_decision(1_000), 1_000).unwrap();
    assert_eq!(a1.decide(&charter, true), Ok(AppealStatus::Reversed));
    assert_eq!(a1.decide(&charter, false), Err(AppealError::AlreadyClosed));
    assert_eq!(a1.decide(&charter, true), Err(AppealError::AlreadyClosed));
    assert_eq!(a1.status(), AppealStatus::Reversed);

    // Escalation through final level ends in Upheld; replaying reversal fails.
    let mut a2 = Appeal::file(&charter, community_decision(1_000), 1_000).unwrap();
    assert_eq!(
        a2.decide(&charter, false),
        Ok(AppealStatus::Open { level: 2 })
    );
    assert_eq!(a2.decide(&charter, false), Ok(AppealStatus::Upheld));
    assert_eq!(a2.decide(&charter, true), Err(AppealError::AlreadyClosed));
    assert_eq!(a2.status(), AppealStatus::Upheld);
}

#[test]
fn duplicate_reviewer_approvals_cannot_inflate_pre_approval_quorum() {
    let mut charter = default_charter();
    charter.pre_approval = true;
    charter.pre_approval_reviewers = 3;

    let mut queue = PreApprovalQueue::new();
    assert_eq!(
        queue.submit(&charter, 100),
        Ok(QueueState::Queued {
            approvals: 0,
            required: 3,
        })
    );

    // Replaying the same reviewer 5 times keeps approvals at 1.
    for _ in 0..5 {
        assert_eq!(
            queue.approve(&charter, 100, "rev-alice"),
            Ok(QueueState::Queued {
                approvals: 1,
                required: 3,
            })
        );
    }
    assert!(!queue.is_published(100));

    assert_eq!(
        queue.approve(&charter, 100, "rev-bob"),
        Ok(QueueState::Queued {
            approvals: 2,
            required: 3,
        })
    );
    assert_eq!(
        queue.approve(&charter, 100, "rev-carol"),
        Ok(QueueState::Published)
    );
    assert!(queue.is_published(100));

    // Once published, further approve/reject replays fail with NotQueued.
    assert_eq!(
        queue.approve(&charter, 100, "rev-dave"),
        Err(QueueError::NotQueued)
    );
    assert_eq!(queue.reject(100, "rev-dave"), Err(QueueError::NotQueued));
}

#[test]
fn rejected_and_directly_published_submissions_refuse_replayed_actions() {
    // Pre-approval disabled: direct publish rejects subsequent approvals and rejections.
    let off_charter = default_charter();
    let mut queue = PreApprovalQueue::new();
    assert_eq!(
        queue.submit(&off_charter, 1),
        Ok(QueueState::PublishedDirectly)
    );
    assert!(queue.is_published(1));
    assert_eq!(
        queue.approve(&off_charter, 1, "rev-a"),
        Err(QueueError::NotQueued)
    );
    assert_eq!(queue.reject(1, "rev-a"), Err(QueueError::NotQueued));

    // Pre-approval enabled: rejection is terminal and blocks later approvals.
    let mut on_charter = default_charter();
    on_charter.pre_approval = true;
    on_charter.pre_approval_reviewers = 2;
    assert!(queue.submit(&on_charter, 2).is_ok());
    assert_eq!(queue.reject(2, "rev-a"), Ok(QueueState::Rejected));
    assert!(!queue.is_published(2));
    assert_eq!(
        queue.approve(&on_charter, 2, "rev-b"),
        Err(QueueError::NotQueued)
    );
    assert_eq!(queue.reject(2, "rev-b"), Err(QueueError::NotQueued));
}

#[test]
fn duplicate_submission_ids_and_empty_reviewers_are_rejected() {
    let mut charter = default_charter();
    charter.pre_approval = true;
    charter.pre_approval_reviewers = 2;

    let mut queue = PreApprovalQueue::new();
    assert!(queue.submit(&charter, 77).is_ok());
    assert_eq!(
        queue.submit(&charter, 77),
        Err(QueueError::DuplicateSubmission)
    );

    assert_eq!(
        queue.approve(&charter, 77, ""),
        Err(QueueError::EmptyReviewer)
    );
    // Current contract (constitution_workflow.rs `approve`/`reject`): only
    // the literally empty name is `EmptyReviewer` (`reviewer.is_empty()`);
    // production's own unit tests pin only `""`. A whitespace-only name is
    // a distinct reviewer and counts toward quorum.
    assert_eq!(
        queue.approve(&charter, 77, "   "),
        Ok(QueueState::Queued {
            approvals: 1,
            required: 2,
        })
    );
    assert_eq!(queue.reject(77, ""), Err(QueueError::EmptyReviewer));
    // Likewise, a tab-only reviewer name is non-empty and may reject.
    assert_eq!(queue.reject(77, "\t"), Ok(QueueState::Rejected));
    assert_eq!(
        queue.approve(&charter, 999, "rev-a"),
        Err(QueueError::UnknownSubmission)
    );
    assert_eq!(queue.state(999), None);
}


// ---- fix-forward r11 content-compare union (published/offline-replay-constitution-workflow-20261225-141727z-v3) ----
// Assertions unique to this generation, composed onto the generation
// already on main; main's items above are untouched. Provenance:
// run-2026-12-22-aggregate/compare_cc_r11.json + analyze_cc_r11.json.

#[test]
fn appeal_window_exact_boundaries_and_u64_max_saturation_cc11() {
    let charter = default_charter();
    let d = community_decision(10_000);
    let end = 10_000 + charter.appeal_window_ms;

    // Before decision and 1 ms after window close both fail with OutsideWindow.
    assert_eq!(Appeal::file(&charter, d, 9_999), Err(AppealError::OutsideWindow));
    assert_eq!(Appeal::file(&charter, d, end + 1), Err(AppealError::OutsideWindow));

    // Exact start and exact end both succeed.
    let at_start = Appeal::file(&charter, d, 10_000).unwrap();
    assert_eq!(at_start.status(), AppealStatus::Open { level: 1 });
    let at_end = Appeal::file(&charter, d, end).unwrap();
    assert_eq!(at_end.filed_at_ms(), end);

    // Near u64::MAX, deadline saturates cleanly without wrapping around.
    let late_decision = community_decision(u64::MAX - 5);
    assert!(Appeal::file(&charter, late_decision, u64::MAX).is_ok());
    assert_eq!(
        Appeal::file(&charter, late_decision, u64::MAX - 6),
        Err(AppealError::OutsideWindow)
    );
}

#[test]
fn duplicate_submission_ids_and_empty_reviewers_are_rejected_cc11() {
    let mut charter = default_charter();
    charter.pre_approval = true;
    charter.pre_approval_reviewers = 2;

    let mut queue = PreApprovalQueue::new();
    assert!(queue.submit(&charter, 77).is_ok());
    assert_eq!(
        queue.submit(&charter, 77),
        Err(QueueError::DuplicateSubmission)
    );

    assert_eq!(
        queue.approve(&charter, 77, ""),
        Err(QueueError::EmptyReviewer)
    );
    assert_eq!(
        queue.approve(&charter, 77, "   "),
        Err(QueueError::EmptyReviewer)
    );
    assert_eq!(queue.reject(77, ""), Err(QueueError::EmptyReviewer));
    assert_eq!(queue.reject(77, "\t"), Err(QueueError::EmptyReviewer));
    assert_eq!(
        queue.approve(&charter, 999, "rev-a"),
        Err(QueueError::UnknownSubmission)
    );
    assert_eq!(queue.state(999), None);
}

#[test]
fn terminal_appeal_states_refuse_replayed_decisions_cc11() {
    let mut charter = default_charter();
    charter.appeal_levels = 2;

    // Reversal at level 1 is terminal; replaying uphold or reverse fails.
    let mut a1 = Appeal::file(&charter, community_decision(1_000), 1_000).unwrap();
    assert_eq!(a1.decide(&charter, true), Ok(AppealStatus::Reversed));
    assert_eq!(a1.decide(&charter, false), Err(AppealError::AlreadyClosed));
    assert_eq!(a1.decide(&charter, true), Err(AppealError::AlreadyClosed));
    assert_eq!(a1.status(), AppealStatus::Reversed);

    // Escalation through final level ends in Upheld; replaying reversal fails.
    let mut a2 = Appeal::file(&charter, community_decision(1_000), 1_000).unwrap();
    assert_eq!(a2.decide(&charter, false), Ok(AppealStatus::Open { level: 2 }));
    assert_eq!(a2.decide(&charter, false), Ok(AppealStatus::Upheld));
    assert_eq!(a2.decide(&charter, true), Err(AppealError::AlreadyClosed));
    assert_eq!(a2.status(), AppealStatus::Upheld);
}
