#![allow(clippy::unwrap_used, clippy::expect_used)]

//! Cross-module property-based tests for the `constitution_workflow × shared_review
//! × agent_majority` seam (`Refs #4403`, `Refs #25105`).

use id_caps::agent_majority::{
    Entrant, ParticipantKind, PresenceRoster, ProfileStore, ReviewProminence, VISITOR_ROLE,
    WorldProfile, starter_visitor_role,
};
use id_caps::constitution::{Authority, Charter, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};
use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{NOT_PERMITTED, SharedDecision, SharedOp};
use id_caps::work_surfaces::{
    EVENT_DOCUMENT_REVIEW, EVENT_ITEM_MOVE, ReviewState, SurfaceId,
};
use proptest::prelude::*;

fn arb_power() -> impl Strategy<Value = Power> {
    prop::sample::select(Power::ALL.to_vec())
}

proptest! {
    #[test]
    fn appeal_authority_partition_and_level_escalation_laws(
        power in arb_power(),
        decided_at_ms in 0_u64..1_000_000,
        offset_ms in 0_u64..=14 * 24 * 60 * 60 * 1000,
        appeal_levels in 1_u8..=4,
    ) {
        let mut charter = Charter::default();
        charter.appeal_levels = appeal_levels;
        prop_assert!(charter.validate().is_ok());

        let decision = AppealedDecision {
            power,
            decided_at_ms,
        };
        let now_ms = decided_at_ms.saturating_add(offset_ms);
        let filed = Appeal::file(&charter, decision, now_ms);

        match power.authority() {
            Authority::Community => {
                let mut appeal = filed.expect("community power within window is appealable");
                prop_assert_eq!(appeal.decision(), decision);
                prop_assert_eq!(appeal.filed_at_ms(), now_ms);
                prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });

                // Upholding through every level reaches Upheld on the final level.
                for step in 1..=appeal_levels {
                    let st = appeal.decide(&charter, false).expect("open appeal advances");
                    if step < appeal_levels {
                        prop_assert_eq!(st, AppealStatus::Open { level: step + 1 });
                    } else {
                        prop_assert_eq!(st, AppealStatus::Upheld);
                    }
                }
                // Terminal appeal rejects further decisions.
                prop_assert_eq!(
                    appeal.decide(&charter, true),
                    Err(AppealError::AlreadyClosed)
                );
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

    #[test]
    fn appeal_rejects_outside_window_timestamps(
        decided_at_ms in 10_u64..1_000_000,
        extra_ms in 1_u64..100_000,
    ) {
        let charter = Charter::default();
        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms,
        };
        let before = Appeal::file(&charter, decision, decided_at_ms - 1);
        prop_assert_eq!(before, Err(AppealError::OutsideWindow));

        let after_deadline = decided_at_ms
            .saturating_add(charter.appeal_window_ms)
            .saturating_add(extra_ms);
        let after = Appeal::file(&charter, decision, after_deadline);
        prop_assert_eq!(after, Err(AppealError::OutsideWindow));
    }

    #[test]
    fn pre_approval_queue_distinct_reviewers_and_rejection_are_terminal(
        submission_id in 1_u64..10_000,
        required in 1_u8..=4,
        pre_approval in any::<bool>(),
    ) {
        let mut charter = Charter::default();
        charter.pre_approval = pre_approval;
        charter.pre_approval_reviewers = required;
        prop_assert!(charter.validate().is_ok());

        let mut queue = PreApprovalQueue::new();
        let state = queue
            .submit(&charter, submission_id)
            .expect("first submission succeeds");
        prop_assert_eq!(
            queue.submit(&charter, submission_id),
            Err(QueueError::DuplicateSubmission)
        );

        if !pre_approval {
            prop_assert_eq!(state, QueueState::PublishedDirectly);
            prop_assert!(queue.is_published(submission_id));
            prop_assert_eq!(
                queue.approve(&charter, submission_id, "rev-1"),
                Err(QueueError::NotQueued)
            );
        } else {
            prop_assert_eq!(
                state,
                QueueState::Queued {
                    approvals: 0,
                    required,
                }
            );
            prop_assert!(!queue.is_published(submission_id));
            prop_assert_eq!(
                queue.approve(&charter, submission_id, ""),
                Err(QueueError::EmptyReviewer)
            );

            // Repeat approval by the same reviewer is idempotent.
            for idx in 1..=required {
                let reviewer = format!("reviewer-{idx}");
                let st1 = queue
                    .approve(&charter, submission_id, &reviewer)
                    .expect("approval succeeds");
                if idx < required {
                    prop_assert_eq!(
                        st1,
                        QueueState::Queued {
                            approvals: idx,
                            required,
                        }
                    );
                    let st2 = queue
                        .approve(&charter, submission_id, &reviewer)
                        .expect("repeat approval is idempotent");
                    prop_assert_eq!(st2, st1);
                } else {
                    prop_assert_eq!(st1, QueueState::Published);
                    prop_assert!(queue.is_published(submission_id));
                }
            }
        }
    }

    #[test]
    fn shared_op_and_world_profile_presence_roster_invariants(
        item_id in 1_u64..50_000,
        seen_version in 0_u64..100,
        reviewed_rev in 0_u64..100,
        human_key in any::<[u8; 32]>(),
        use_agent_majority in any::<bool>(),
    ) {
        let move_op = SharedOp::Move {
            board: "roadmap".to_owned(),
            item: item_id,
            to: "done".to_owned(),
            seen_version,
        };
        prop_assert_eq!(move_op.event_kind(), EVENT_ITEM_MOVE);
        prop_assert_eq!(move_op.surface(), SurfaceId::Board("roadmap".to_owned()));
        prop_assert_eq!(move_op.item(), Some(item_id));
        let move_json = serde_json::to_string(&move_op).expect("serialize SharedOp::Move");
        let move_back: SharedOp = serde_json::from_str(&move_json).expect("deserialize SharedOp::Move");
        prop_assert_eq!(move_back, move_op);

        let rev_op = SharedOp::Review {
            document: "charter".to_owned(),
            review: ReviewState::Approved,
            reviewed_revision: reviewed_rev,
        };
        prop_assert_eq!(rev_op.event_kind(), EVENT_DOCUMENT_REVIEW);
        prop_assert_eq!(rev_op.surface(), SurfaceId::Document("charter".to_owned()));
        prop_assert_eq!(rev_op.item(), None);
        prop_assert_eq!(NOT_PERMITTED, "refused:not_permitted");

        let decision = SharedDecision::Denied;
        let dec_json = serde_json::to_string(&decision).expect("serialize SharedDecision");
        let dec_back: SharedDecision =
            serde_json::from_str(&dec_json).expect("deserialize SharedDecision");
        prop_assert_eq!(dec_back, decision);

        // WorldProfile + ProfileStore + PresenceRoster seam.
        let mut registry = RoleRegistry::new("world-alpha");
        registry
            .upsert(starter_visitor_role(), "owner", 1)
            .decision.expect("register starter visitor role");
        let profile = if use_agent_majority {
            WorldProfile::agent_majority()
        } else {
            WorldProfile::ordinary()
        };
        prop_assert_eq!(profile.visitor_role.as_str(), VISITOR_ROLE);
        if use_agent_majority {
            prop_assert!(profile.agent_majority);
            prop_assert_eq!(
                profile.visitor_defaults.review_prominence,
                ReviewProminence::Prominent
            );
        }

        let mut store = ProfileStore::new("world-alpha", "owner");
        store
            .set(&registry, "owner", profile.clone(), 10)
            .expect("owner updates world profile");
        prop_assert_eq!(store.version(), 1);
        prop_assert_eq!(store.profile(), &profile);

        let mut roster = PresenceRoster::new("world-alpha");
        roster
            .enter(
                &registry,
                Entrant::Human {
                    key: human_key,
                    name: "Alice".to_owned(),
                    role: VISITOR_ROLE.to_owned(),
                },
                10,
            )
            .expect("human enters roster");
        let view = roster.view(store.profile());
        prop_assert_eq!(view.humans, 1);
        prop_assert_eq!(view.agents, 0);
        prop_assert_eq!(view.lines.len(), 1);
        prop_assert_eq!(view.lines[0].kind, ParticipantKind::Human);
    }
}
