//! Cross-module property-based tests for `constitution_workflow` and `surface_host`.
//!
//! Run telemetry:
//! - Model: Gemini (runtime exposes only generic name `Gemini`)
//! - Timestamp: 2026-12-26T04:50:55Z (UTC) / 2026-12-25T22:50:55-06:00 (America/Chicago)
//! - Seed: `Gemini|2026-12-26T04:50:55Z|2026-12-25T22:50:55-06:00`

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::BTreeMap;

use id_caps::agent_delegation::AgentId;
use id_caps::constitution::{Charter, MAX_APPEAL_LEVELS, MAX_PRE_APPROVAL_REVIEWERS, Power};
use id_caps::constitution_workflow::{
    Appeal, AppealError, AppealStatus, AppealedDecision, PreApprovalQueue, QueueError, QueueState,
};
use id_caps::role_config::RoleRegistry;
use id_caps::surface_host::{RetryOutcome, SurfaceHost};
use id_caps::work_surfaces::{
    ConflictModel, DocumentDefinition, DocumentPermissions, EditOp, SurfaceActor, SurfaceError,
    SurfaceId, WorkSurfaces,
};
use proptest::prelude::*;

const WORLD: &str = "studio";
const T0: u64 = 1_800_000_000;

fn setup_host_and_registry() -> (RoleRegistry, SurfaceHost) {
    let mut registry = RoleRegistry::new(WORLD);
    registry.install_starters("owner", T0);
    for byte in 1u8..=2u8 {
        let outcome = registry.grant("participant", AgentId([byte; 32]), "owner", T0);
        assert!(outcome.decision.is_ok());
    }
    let owner = SurfaceActor::owner("owner");
    let mut surfaces = WorkSurfaces::new(WORLD);
    let def = DocumentDefinition {
        name: "plan".to_owned(),
        conflict_model: ConflictModel::LastWriterWins,
        roles: BTreeMap::from([(
            "participant".to_owned(),
            DocumentPermissions {
                read: true,
                edit: true,
                review: true,
            },
        )]),
    };
    surfaces.define_document(&owner, def, T0).unwrap();
    (registry, SurfaceHost::new(surfaces))
}

proptest! {
    #[test]
    fn appeal_window_boundaries_and_non_community_refusals(
        decided_at_ms in 1u64..=10_000_000_000u64,
        offset in 0u64..=86_400_000u64,
    ) {
        let charter = Charter::default();
        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms,
        };

        let in_window = decided_at_ms.saturating_add(offset % (charter.appeal_window_ms + 1));
        let appeal = Appeal::file(&charter, decision, in_window).unwrap();
        prop_assert_eq!(appeal.decision(), decision);
        prop_assert_eq!(appeal.filed_at_ms(), in_window);
        prop_assert_eq!(appeal.status(), AppealStatus::Open { level: 1 });

        let encoded = serde_json::to_string(&appeal).unwrap();
        let decoded: Appeal = serde_json::from_str(&encoded).unwrap();
        prop_assert_eq!(decoded, appeal);

        prop_assert_eq!(
            Appeal::file(&charter, decision, decided_at_ms - 1).unwrap_err(),
            AppealError::OutsideWindow
        );
        let after = decided_at_ms + charter.appeal_window_ms + 1;
        prop_assert_eq!(
            Appeal::file(&charter, decision, after).unwrap_err(),
            AppealError::OutsideWindow
        );

        for (power, expected) in [
            (Power::RunWorld, AppealError::HostDecision),
            (Power::RevokeParticipant, AppealError::AdminDecision),
            (Power::Attribution, AppealError::InvariantDecision),
        ] {
            let non_comm = AppealedDecision { power, decided_at_ms };
            prop_assert_eq!(Appeal::file(&charter, non_comm, decided_at_ms).unwrap_err(), expected);
        }
    }

    #[test]
    fn appeal_escalation_upholds_at_final_level_and_reverse_closes_immediately(
        levels in 1u8..=MAX_APPEAL_LEVELS,
        reverse_at in 0u8..=MAX_APPEAL_LEVELS,
    ) {
        let mut charter = Charter::default();
        charter.appeal_levels = levels;
        let decision = AppealedDecision {
            power: Power::ContentRules,
            decided_at_ms: 1_000,
        };

        let mut up = Appeal::file(&charter, decision, 1_000).unwrap();
        for step in 1u8..=levels {
            let st = up.decide(&charter, false).unwrap();
            if step < levels {
                prop_assert_eq!(st, AppealStatus::Open { level: step + 1 });
            } else {
                prop_assert_eq!(st, AppealStatus::Upheld);
            }
        }
        prop_assert_eq!(up.decide(&charter, false).unwrap_err(), AppealError::AlreadyClosed);

        let mut rev = Appeal::file(&charter, decision, 1_000).unwrap();
        let target = reverse_at % levels;
        for _ in 0..target {
            let _ = rev.decide(&charter, false).unwrap();
        }
        prop_assert_eq!(rev.decide(&charter, true).unwrap(), AppealStatus::Reversed);
        prop_assert_eq!(rev.decide(&charter, false).unwrap_err(), AppealError::AlreadyClosed);
    }

    #[test]
    fn pre_approval_queue_transitions_and_idempotent_reviewer_dedup(
        id in any::<u64>(),
        required in 1u8..=MAX_PRE_APPROVAL_REVIEWERS,
    ) {
        let mut charter = Charter::default();
        charter.pre_approval = true;
        charter.pre_approval_reviewers = required;

        let mut queue = PreApprovalQueue::new();
        let initial = queue.submit(&charter, id).unwrap();
        prop_assert_eq!(initial, QueueState::Queued { approvals: 0, required });
        prop_assert!(!queue.is_published(id));
        prop_assert_eq!(queue.submit(&charter, id).unwrap_err(), QueueError::DuplicateSubmission);
        prop_assert_eq!(queue.approve(&charter, id, "").unwrap_err(), QueueError::EmptyReviewer);

        for idx in 1u8..=required {
            let reviewer = format!("rev-{idx}");
            let st = queue.approve(&charter, id, &reviewer).unwrap();
            if idx < required {
                prop_assert_eq!(st, QueueState::Queued { approvals: idx, required });
                let again = queue.approve(&charter, id, &reviewer).unwrap();
                prop_assert_eq!(again, QueueState::Queued { approvals: idx, required });
            } else {
                prop_assert_eq!(st, QueueState::Published);
            }
        }
        prop_assert!(queue.is_published(id));
        prop_assert_eq!(queue.reject(id, "mod").unwrap_err(), QueueError::NotQueued);
    }

    #[test]
    fn surface_host_retry_outcome_and_edit_lifecycle(
        revision in any::<u64>(),
        rejections in any::<u32>(),
        text in "[a-zA-Z0-9 _-]{1,32}",
    ) {
        let edited = RetryOutcome::Edited { revision, rejections };
        prop_assert!(edited.is_edited());
        prop_assert!(!edited.is_abandoned());
        prop_assert_eq!(edited.revision(), Some(revision));
        prop_assert_eq!(edited.rejections(), rejections);
        prop_assert_eq!(edited.had_conflicts(), rejections > 0);

        let abandoned = RetryOutcome::Abandoned { rejections };
        prop_assert!(!abandoned.is_edited());
        prop_assert!(abandoned.is_abandoned());
        prop_assert_eq!(abandoned.revision(), None);
        prop_assert_eq!(abandoned.rejections(), rejections);
        prop_assert_eq!(abandoned.had_conflicts(), rejections > 0);

        let (registry, host) = setup_host_and_registry();
        prop_assert!(host.serializes());
        let editor1 = SurfaceActor::agent(AgentId([1u8; 32]), "participant");
        let editor2 = SurfaceActor::agent(AgentId([2u8; 32]), "participant");

        let out = host
            .edit_with_retry(&registry, &editor1, "plan", 3, T0 + 1, |_view, _stale| {
                Some(EditOp::Append { text: text.clone() })
            })
            .unwrap();
        prop_assert!(out.is_edited());
        prop_assert_eq!(out.rejections(), 0);
        prop_assert!(!out.had_conflicts());

        let ab = host
            .edit_with_retry(&registry, &editor1, "plan", 3, T0 + 2, |_view, _stale| None)
            .unwrap();
        prop_assert_eq!(ab, RetryOutcome::Abandoned { rejections: 0 });

        let mut injected_conflict = false;
        let retried = host
            .edit_with_retry(&registry, &editor1, "plan", 3, T0 + 3, |_view, stale| {
                if !injected_conflict {
                    injected_conflict = true;
                    let surface = SurfaceId::Document("plan".to_owned());
                    let cur_rev = host.read(|s| s.document(&registry, &editor2, "plan", T0 + 3).unwrap().revision);
                    host.write(&editor2, &surface, T0 + 3, |s| {
                        s.edit_document(
                            &registry,
                            &editor2,
                            "plan",
                            EditOp::Append { text: "other".to_owned() },
                            cur_rev,
                            T0 + 3,
                        )
                    })
                    .unwrap();
                } else {
                    assert!(stale.is_some());
                }
                Some(EditOp::Append { text: text.clone() })
            })
            .unwrap();
        prop_assert!(retried.is_edited());
        prop_assert_eq!(retried.rejections(), 1);
        prop_assert!(retried.had_conflicts());

        let exhausted = host.edit_with_retry(&registry, &editor1, "plan", 1, T0 + 4, |_view, _| {
            let surface = SurfaceId::Document("plan".to_owned());
            let cur_rev = host.read(|s| s.document(&registry, &editor2, "plan", T0 + 4).unwrap().revision);
            host.write(&editor2, &surface, T0 + 4, |s| {
                s.edit_document(
                    &registry,
                    &editor2,
                    "plan",
                    EditOp::Append { text: "race".to_owned() },
                    cur_rev,
                    T0 + 4,
                )
            })
            .unwrap();
            Some(EditOp::Append { text: text.clone() })
        });
        prop_assert!(matches!(exhausted, Err(SurfaceError::StaleDecision(_))));
        let _surfaces = host.into_surfaces();
    }
}
