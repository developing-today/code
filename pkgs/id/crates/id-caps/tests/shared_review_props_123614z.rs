//! Property-based integration tests for `id_caps::shared_review`.
//!
//! Run tag: `123614z` (`Gemini`, `2027-01-01T12:36:14Z` / `2027-01-01T06:36:14-06:00`).

use id_caps::shared_review::{
    DecideError, OfferRefusal, SURFACE_ACT_CHARGE, SharedEditQueue, SharedOp, SpendCharger,
    SurfaceSpend, requesting_agents, surface_delta,
};
use id_caps::work_surfaces::{ItemDraft, Priority, SurfaceId, WorkSurfaces};
use proptest::prelude::*;

fn valid_name() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_-]{0,23}".prop_map(String::from)
}

fn any_shared_op() -> impl Strategy<Value = SharedOp> {
    (
        valid_name(),
        "[a-zA-Z0-9 _-]{1,24}".prop_map(String::from),
        1u64..1000u64,
        1u64..1000u64,
    )
        .prop_flat_map(|(name, title, item, ver)| {
            prop_oneof![
                Just(SharedOp::Create {
                    board: name.clone(),
                    draft: ItemDraft {
                        title,
                        description: String::new(),
                        priority: Priority::Normal,
                        blocked_by: Default::default(),
                        artifacts: Vec::new(),
                    },
                }),
                Just(SharedOp::Move {
                    board: name,
                    item,
                    to: String::from("doing"),
                    seen_version: ver,
                }),
            ]
        })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn shared_op_roundtrips_serde_json_and_preserves_surface_and_item(op in any_shared_op()) {
        let json = serde_json::to_string(&op)
            .map_err(|e| TestCaseError::fail(format!("serialize failed: {e}")))?;
        let decoded: SharedOp = serde_json::from_str(&json)
            .map_err(|e| TestCaseError::fail(format!("deserialize failed: {e}")))?;
        prop_assert_eq!(&decoded, &op);
        prop_assert!(!decoded.event_kind().is_empty());
        match &decoded {
            SharedOp::Create { board, .. } => {
                prop_assert_eq!(decoded.surface(), SurfaceId::Board(board.clone()));
                prop_assert_eq!(decoded.item(), None);
            }
            SharedOp::Move { board, item, .. } => {
                prop_assert_eq!(decoded.surface(), SurfaceId::Board(board.clone()));
                prop_assert_eq!(decoded.item(), Some(*item));
            }
            SharedOp::Edit { document, .. } | SharedOp::Review { document, .. } => {
                prop_assert_eq!(decoded.surface(), SurfaceId::Document(document.clone()));
                prop_assert_eq!(decoded.item(), None);
            }
        }
    }

    #[test]
    fn queue_new_and_default_start_empty_and_reject_unknown_decisions(
        ttl in 1u64..10_000u64,
        request_id in 1u64..10_000u64,
        approver in valid_name(),
        now in 0u64..10_000u64,
    ) {
        let mut queue = SharedEditQueue::new(ttl);
        prop_assert!(queue.pending().is_empty());
        prop_assert!(queue.resolutions().is_empty());
        prop_assert!(queue.expire(now).is_empty());
        prop_assert_eq!(queue.deny(request_id, &approver, now), Err(DecideError::NotPending));

        let def_queue = SharedEditQueue::default();
        prop_assert!(def_queue.pending().is_empty());
        prop_assert!(def_queue.resolutions().is_empty());
    }

    #[test]
    fn error_codes_are_stable_and_non_empty(req_id in 1u64..1000u64, owner in valid_name()) {
        let offer_variants = [
            OfferRefusal::NotAnAgent,
            OfferRefusal::QueueingOff,
            OfferRefusal::NotACeilingRefusal,
            OfferRefusal::AlreadyHeld { request_id: req_id },
        ];
        for v in offer_variants {
            prop_assert!(!v.code().is_empty());
        }
        let decide_variants = [
            DecideError::NotPending,
            DecideError::Expired,
            DecideError::NotOwner { owner },
        ];
        for v in decide_variants {
            prop_assert!(!v.code().is_empty());
        }
    }

    #[test]
    fn spend_from_audit_empty_and_charger_cursor_start_at_zero(
        agent in valid_name(),
        role in valid_name(),
    ) {
        let spend = SurfaceSpend::from_audit(&[], &[], SURFACE_ACT_CHARGE);
        prop_assert!(spend.by_agent.is_empty());
        prop_assert!(spend.by_role.is_empty());
        prop_assert!(spend.charged.is_empty());
        prop_assert_eq!(spend.agent(&agent), Default::default());
        prop_assert_eq!(spend.role(&role), Default::default());

        let charger = SpendCharger::new();
        prop_assert_eq!(charger.cursor(), 0);
        prop_assert!(requesting_agents(&[]).is_empty());
    }

    #[test]
    fn surface_delta_empty_world_never_panics(
        world in valid_name(),
        since in prop::option::of(0u64..10_000u64),
        through in 0u64..10_000u64,
    ) {
        let surfaces = WorkSurfaces::new(world);
        let _summary = surface_delta(&surfaces, since, through);
    }
}
