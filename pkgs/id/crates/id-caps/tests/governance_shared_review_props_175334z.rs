//! Property-based tests for `id_caps::governance` and `id_caps::shared_review`.
//!
//! Producer run: 2026-12-30T17:53:34Z (2026-12-30T11:53:34-06:00)
//! Seed: Gemini|2026-12-30T17:53:34Z|2026-12-30T11:53:34-06:00
//! Refs #4403, Refs #25105

use id_caps::governance::GovernanceScopes;
use id_caps::shared_review::{NOT_PERMITTED, SURFACE_ACT_CHARGE, SharedOp, surface_delta};
use id_caps::work_surfaces::{
    EVENT_DOCUMENT_EDIT, EVENT_DOCUMENT_REVIEW, EVENT_ITEM_MOVE, EditOp, ReviewState, SurfaceId,
    WorkSurfaces,
};
use proptest::prelude::*;

const VALID_SCOPE_NAMES: [&str; 9] = [
    "flag",
    "hide",
    "close_report",
    "decide_appeal",
    "revoke",
    "admit",
    "expel",
    "succeed",
    "delegate",
];

proptest! {
    #[test]
    fn governance_scopes_bit_mask_and_lattice_laws(raw_a in any::<u16>(), raw_b in any::<u16>()) {
        let all_bits = GovernanceScopes::all_recognized().bits();
        let valid_a = GovernanceScopes::from_bits(raw_a);
        prop_assert_eq!(valid_a.is_some(), raw_a & !all_bits == 0);

        let a = GovernanceScopes::from_bits(raw_a & all_bits).unwrap_or(GovernanceScopes::EMPTY);
        let b = GovernanceScopes::from_bits(raw_b & all_bits).unwrap_or(GovernanceScopes::EMPTY);

        // Commutativity, idempotence, absorption, containment.
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert_eq!(a.intersect(b), b.intersect(a));
        prop_assert_eq!(a.union(a), a);
        prop_assert_eq!(a.intersect(a), a);
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(a.contains(a.intersect(b)));
        prop_assert_eq!(a.is_successor(), a.contains(GovernanceScopes::SUCCEED));
        prop_assert_eq!(a.is_moderator(), a.contains(GovernanceScopes::MODERATION));
    }

    #[test]
    fn governance_scopes_attenuation_requires_delegate_and_subset(
        parent_raw in 0u16..=0x01ffu16,
        req_raw in 0u16..=0x01ffu16,
    ) {
        let parent = GovernanceScopes::from_bits(parent_raw).unwrap_or(GovernanceScopes::EMPTY);
        let req = GovernanceScopes::from_bits(req_raw).unwrap_or(GovernanceScopes::EMPTY);

        let attenuated = parent.attenuate(req);
        let expected = parent.contains(GovernanceScopes::DELEGATE) && parent.contains(req);
        prop_assert_eq!(attenuated.is_some(), expected);
        if let Some(child) = attenuated {
            prop_assert_eq!(child, req);
            prop_assert!(parent.contains(child));
        }
    }

    #[test]
    fn governance_scopes_from_names_and_roles(
        indices in prop::collection::vec(0usize..9usize, 0..12),
        bad_name in "unknown_[a-z]{1,10}",
    ) {
        let names: Vec<&str> = indices.iter().map(|&i| VALID_SCOPE_NAMES[i]).collect();
        let parsed = GovernanceScopes::from_names(names.iter().copied());
        prop_assert!(parsed.is_some());

        let mut with_bad = names;
        with_bad.push(bad_name.as_str());
        prop_assert_eq!(GovernanceScopes::from_names(with_bad), None);

        prop_assert_eq!(
            GovernanceScopes::from_role("moderator"),
            Some(GovernanceScopes::MODERATION)
        );
        prop_assert_eq!(GovernanceScopes::from_role(&bad_name), None);
    }

    #[test]
    fn shared_op_metadata_and_surface_delta_empty_invariants(
        board in "[a-z][a-z0-9_-]{1,16}",
        doc in "[a-z][a-z0-9_-]{1,16}",
        item_id in 1u64..100_000u64,
        rev in 0u64..1_000u64,
        through in 0u64..1_000_000u64,
    ) {
        prop_assert_eq!(NOT_PERMITTED, "refused:not_permitted");
        prop_assert_eq!(SURFACE_ACT_CHARGE.tool_calls, 1);
        prop_assert_eq!(SURFACE_ACT_CHARGE.frames, 0);
        prop_assert_eq!(SURFACE_ACT_CHARGE.program_invocations, 0);

        let mv = SharedOp::Move {
            board: board.clone(),
            item: item_id,
            to: String::from("done"),
            seen_version: rev,
        };
        prop_assert_eq!(mv.event_kind(), EVENT_ITEM_MOVE);
        prop_assert_eq!(mv.item(), Some(item_id));
        prop_assert_eq!(mv.surface(), SurfaceId::Board(board));

        let edit = SharedOp::Edit {
            document: doc.clone(),
            edit: EditOp::Replace {
                body: String::from("updated"),
            },
            decided_against: rev,
        };
        prop_assert_eq!(edit.event_kind(), EVENT_DOCUMENT_EDIT);
        prop_assert_eq!(edit.item(), None);
        prop_assert_eq!(edit.surface(), SurfaceId::Document(doc.clone()));

        let review = SharedOp::Review {
            document: doc.clone(),
            review: ReviewState::Approved,
            reviewed_revision: rev,
        };
        prop_assert_eq!(review.event_kind(), EVENT_DOCUMENT_REVIEW);
        prop_assert_eq!(review.item(), None);
        prop_assert_eq!(review.surface(), SurfaceId::Document(doc));

        // Empty WorkSurfaces yields an empty VisitorSummary for any time window.
        let surfaces = WorkSurfaces::new();
        let summary = surface_delta(&surfaces, None, through);
        prop_assert!(summary.changes.is_empty());
    }
}
