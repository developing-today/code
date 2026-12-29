//! Property-based tests for `creation_cap` and `shared_review` invariants.
//!
//! Telemetry:
//! - Active Model: Gemini (generic runtime name)
//! - Run Timestamp: 2026-12-28T01:32:43Z / 2026-12-27T19:32:43-06:00
//! - Seed: Gemini|2026-12-28T01:32:43Z|2026-12-27T19:32:43-06:00
//! - Refs #4403, Refs #25105

use id_caps::creation_cap::{
    CreationRights, GrantId, MAX_KIND_LEN, MAX_NAMESPACE_LEN, NameError, Namespace, ObjectKind,
};
use id_caps::shared_review::SharedOp;
use id_caps::work_surfaces::{
    EVENT_DOCUMENT_EDIT, EVENT_DOCUMENT_REVIEW, EVENT_ITEM_MOVE, EditOp, ReviewState, SurfaceId,
};
use proptest::prelude::*;

proptest! {
    #[test]
    fn creation_cap_namespace_kind_rights_and_grant_id_laws(
        seg_a in "[a-zA-Z0-9._-]{1,12}",
        seg_b in "[a-zA-Z0-9._-]{1,12}",
        kind_raw in "[a-z0-9._-]{1,16}",
        raw_a in 0u8..=0b11u8,
        raw_b in 0u8..=0b11u8,
        high_bit in 2u32..8u32,
        grant_bytes in any::<[u8; 32]>(),
    ) {
        let ns_str = format!("{seg_a}/{seg_b}");
        let ns = Namespace::new(&ns_str)
            .map_err(|e| TestCaseError::fail(format!("Namespace::new({ns_str}) failed: {e}")))?;
        prop_assert_eq!(ns.as_str(), ns_str.as_str());

        prop_assert_eq!(Namespace::new(""), Err(NameError::Empty));
        prop_assert_eq!(Namespace::new(&format!("{seg_a}//{seg_b}")), Err(NameError::EmptySegment));
        prop_assert!(matches!(
            Namespace::new(&"a".repeat(MAX_NAMESPACE_LEN + 1)),
            Err(NameError::TooLong { .. })
        ), "expected Err(NameError::TooLong)");
        prop_assert_eq!(Namespace::new(&format!("{seg_a} {seg_b}")), Err(NameError::BadChar(' ')));

        let kind = ObjectKind::new(&kind_raw)
            .map_err(|e| TestCaseError::fail(format!("ObjectKind::new({kind_raw}) failed: {e}")))?;
        prop_assert_eq!(kind.as_str(), kind_raw.as_str());
        prop_assert_eq!(ObjectKind::new(""), Err(NameError::Empty));
        prop_assert!(matches!(
            ObjectKind::new(&"k".repeat(MAX_KIND_LEN + 1)),
            Err(NameError::TooLong { .. })
        ), "expected Err(NameError::TooLong)");
        prop_assert_eq!(ObjectKind::new("UpperBad"), Err(NameError::BadChar('U')));

        let a = CreationRights::from_bits(raw_a)
            .ok_or_else(|| TestCaseError::fail("valid 2-bit rights rejected"))?;
        let b = CreationRights::from_bits(raw_b)
            .ok_or_else(|| TestCaseError::fail("valid 2-bit rights rejected"))?;
        prop_assert_eq!(CreationRights::from_bits(raw_a | (1u8 << high_bit)), None);
        prop_assert_eq!(a.bits(), raw_a);
        prop_assert_eq!(a.union(b), b.union(a));
        prop_assert!(a.union(b).contains(a));
        prop_assert!(a.union(b).contains(b));
        prop_assert!(CreationRights::ALL.contains(a));

        let gid = GrantId(grant_bytes);
        let hex = gid.to_string();
        prop_assert_eq!(hex.len(), 64);
        prop_assert!(hex.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    }

    #[test]
    fn shared_review_op_projections_and_serde_round_trip(
        board in "[a-z][a-z0-9-]{1,12}",
        doc in "[a-z][a-z0-9-]{1,12}",
        item_id in 1u64..=10_000u64,
        ver in 0u64..=1_000u64,
        text in "[a-zA-Z0-9 _-]{1,24}",
    ) {
        let mv = SharedOp::Move {
            board: board.clone(),
            item: item_id,
            to: "done".to_owned(),
            seen_version: ver,
        };
        prop_assert_eq!(mv.event_kind(), EVENT_ITEM_MOVE);
        prop_assert_eq!(mv.surface(), SurfaceId::Board(board));
        prop_assert_eq!(mv.item(), Some(item_id));
        let mv_json = serde_json::to_string(&mv)
            .map_err(|e| TestCaseError::fail(format!("SharedOp::Move serialize failed: {e}")))?;
        let mv_rt: SharedOp = serde_json::from_str(&mv_json)
            .map_err(|e| TestCaseError::fail(format!("SharedOp::Move deserialize failed: {e}")))?;
        prop_assert_eq!(mv_rt, mv);

        let edit = SharedOp::Edit {
            document: doc.clone(),
            edit: EditOp::Append { text },
            decided_against: ver,
        };
        prop_assert_eq!(edit.event_kind(), EVENT_DOCUMENT_EDIT);
        prop_assert_eq!(edit.surface(), SurfaceId::Document(doc.clone()));
        prop_assert_eq!(edit.item(), None);

        let review = SharedOp::Review {
            document: doc.clone(),
            review: ReviewState::Draft,
            reviewed_revision: ver,
        };
        prop_assert_eq!(review.event_kind(), EVENT_DOCUMENT_REVIEW);
        prop_assert_eq!(review.surface(), SurfaceId::Document(doc));
        prop_assert_eq!(review.item(), None);
    }
}
