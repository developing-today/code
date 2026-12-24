#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::shared_review::{
    NOT_PERMITTED, SURFACE_ACT_CHARGE, SharedEditQueue, SharedOp, SpendCharger, requesting_agents,
};
use id_caps::work_surfaces::{EditOp, ItemDraft, Priority, ReviewState, SurfaceId};

#[test]
fn shared_op_reports_surface_item_and_event_kind() {
    let create = SharedOp::Create {
        board: "tasks".to_owned(),
        draft: ItemDraft {
            artifacts: Vec::new(),
            blocked_by: std::collections::BTreeSet::new(),
            title: "Audit".to_owned(),
            description: "Check invariants".to_owned(),
            priority: Priority::Normal,
        },
    };
    assert_eq!(create.surface(), SurfaceId::Board("tasks".to_owned()));
    assert_eq!(create.item(), None);
    assert!(!create.event_kind().is_empty());

    let mv = SharedOp::Move {
        board: "tasks".to_owned(),
        item: 7,
        to: "done".to_owned(),
        seen_version: 1,
    };
    assert_eq!(mv.item(), Some(7));

    let edit = SharedOp::Edit {
        document: "spec".to_owned(),
        edit: EditOp::Append {
            text: "\nline".to_owned(),
        },
        decided_against: 0,
    };
    assert_eq!(edit.surface(), SurfaceId::Document("spec".to_owned()));

    let review = SharedOp::Review {
        document: "spec".to_owned(),
        review: ReviewState::Approved,
        reviewed_revision: 1,
    };
    assert_eq!(review.surface(), SurfaceId::Document("spec".to_owned()));
}

#[test]
fn shared_edit_queue_starts_empty_and_rejects_unknown_deny() {
    let mut queue = SharedEditQueue::new(3600);
    assert!(queue.pending().is_empty());
    assert!(queue.resolutions().is_empty());
    assert!(queue.expire(1_700_000_000).is_empty());
    assert!(queue.deny(404, "owner", 1_700_000_000).is_err());
    assert_eq!(NOT_PERMITTED, "refused:not_permitted");
    assert!(SURFACE_ACT_CHARGE.tool_calls >= 1);
}

#[test]
fn spend_charger_starts_at_zero_and_empty_resolutions_yield_no_agents() {
    let charger = SpendCharger::new();
    assert_eq!(charger.cursor(), 0);
    assert!(requesting_agents(&[]).is_empty());
}
