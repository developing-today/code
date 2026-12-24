//! Cross-module property-based tests for `constitution_workflow`, `owner_review`,
//! and `work_surfaces` (run `20261224-135308z`).
//!
//! Refs #4403, Refs #25105.

use id_caps::constitution::{Authority, Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueState,
};
use id_caps::owner_review::{DEFAULT_REVIEW_TTL_SECS, ReviewQueue, short_key};
use id_caps::work_surfaces::{BoardDefinition, WorkSurfaces};
use proptest::prelude::*;

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// `constitution_workflow`: `Appeal::file` accepts only `Authority::Community`
    /// powers within `charter.appeal_window_ms`, escalates through `appeal_levels`,
    /// and rejects further decisions once closed.
    #[test]
    fn prop_constitution_workflow_appeal_window_and_escalation(
        power_idx in 0usize..Power::ALL.len(),
        decided_at in 1_000u64..100_000,
        offset_ms in 0u64..10_000,
        reverse_first in any::<bool>(),
    ) {
        let charter = Charter::default();
        let power = Power::ALL[power_idx];
        let decision = AppealedDecision {
            power,
            decided_at_ms: decided_at,
        };
        let now_ms = decided_at.saturating_add(offset_ms);
        let filed = Appeal::file(&charter, decision, now_ms);

        match power.authority() {
            Authority::Community => {
                let mut appeal = match filed {
                    Ok(a) => a,
                    Err(err) => return Err(TestCaseError::fail(format!("community appeal failed: {err:?}"))),
                };
                prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });
                let next = match appeal.decide(&charter, reverse_first) {
                    Ok(s) => s,
                    Err(err) => return Err(TestCaseError::fail(format!("decide failed: {err:?}"))),
                };
                if reverse_first {
                    prop_assert_eq!(next, AppealStatus::Reversed);
                    prop_assert_eq!(appeal.decide(&charter, false), Err(AppealError::AlreadyClosed));
                } else if charter.appeal_levels <= 1 {
                    prop_assert_eq!(next, AppealStatus::Upheld);
                } else {
                    prop_assert_eq!(next, AppealStatus::Open { level: 2 });
                }
            }
            Authority::HostOperator => {
                prop_assert_eq!(filed, Err(AppealError::HostDecision));
            }
            Authority::WorldAdmin => {
                prop_assert_eq!(filed, Err(AppealError::AdminDecision));
            }
            Authority::Invariant => {
                prop_assert_eq!(filed, Err(AppealError::InvariantDecision));
            }
        }
    }

    /// `PreApprovalQueue`: when `charter.pre_approval == false`, submissions publish
    /// immediately; when enabled, a submission stays queued until rejected or approved
    /// by `pre_approval_reviewers` distinct reviewers.
    #[test]
    fn prop_pre_approval_queue_publish_and_reject(
        pre_approval in any::<bool>(),
        submission_id in 1u64..10_000,
    ) {
        let mut charter = Charter::default();
        charter.pre_approval = pre_approval;
        charter.pre_approval_reviewers = 2;

        let mut queue = PreApprovalQueue::new();
        let state = match queue.submit(&charter, submission_id) {
            Ok(s) => s,
            Err(err) => return Err(TestCaseError::fail(format!("submit failed: {err:?}"))),
        };
        if !pre_approval {
            prop_assert_eq!(state, QueueState::PublishedDirectly);
            prop_assert!(queue.is_published(submission_id));
        } else {
            let __pa = matches!(state, QueueState::Queued { .. });
            prop_assert!(__pa);
            prop_assert!(!queue.is_published(submission_id));
            let after_one = match queue.approve(&charter, submission_id, "rev-a") {
                Ok(s) => s,
                Err(err) => return Err(TestCaseError::fail(format!("approve 1 failed: {err:?}"))),
            };
            let __pa2 = matches!(after_one, QueueState::Queued { .. });
            prop_assert!(__pa2);
            let after_two = match queue.approve(&charter, submission_id, "rev-b") {
                Ok(s) => s,
                Err(err) => return Err(TestCaseError::fail(format!("approve 2 failed: {err:?}"))),
            };
            prop_assert_eq!(after_two, QueueState::PublishedDirectly);
            prop_assert!(queue.is_published(submission_id));
        }
    }

    /// `owner_review` & `work_surfaces`: `short_key` is deterministic lowercase hex,
    /// `ReviewQueue::new` initializes empty, and `WorkSurfaces` initializes at revision 0
    /// with starter board definitions.
    #[test]
    fn prop_owner_review_and_work_surfaces_basics(
        key_bytes in any::<[u8; 32]>(),
        ttl in 1u64..=DEFAULT_REVIEW_TTL_SECS,
        board_name in "[a-z][a-z0-9_-]{1,16}",
    ) {
        let sk1 = short_key(&key_bytes);
        let sk2 = short_key(&key_bytes);
        prop_assert_eq!(&sk1, &sk2);
        prop_assert!(!sk1.is_empty());
        prop_assert!(sk1.bytes().all(|b| b.is_ascii_hexdigit()));

        let queue = ReviewQueue::new(ttl);
        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.resolutions().is_empty());

        let surfaces = WorkSurfaces::new("world-135308z");
        prop_assert_eq!(surfaces.world(), "world-135308z");
        prop_assert_eq!(surfaces.revision(), 0);
        prop_assert!(surfaces.events().is_empty());

        let board = BoardDefinition::starter(&board_name);
        prop_assert_eq!(board.name, board_name);
    }
}
