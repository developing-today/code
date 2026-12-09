#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::shared_review::{
    NOT_PERMITTED, SURFACE_ACT_CHARGE, SharedDecision, SharedOp, surface_delta,
};
use id_caps::work_surfaces::{EditOp, ReviewState, SurfaceId, WorkSurfaces};

#[test]
fn shared_op_reports_kind_surface_and_item() {
    let move_op = SharedOp::Move {
        board: "tasks".to_owned(),
        item: 7,
        to: "done".to_owned(),
        seen_version: 2,
    };
    assert!(!move_op.event_kind().is_empty());
    assert_eq!(move_op.surface(), SurfaceId::Board("tasks".to_owned()));
    assert_eq!(move_op.item(), Some(7));

    let edit_op = SharedOp::Edit {
        document: "notes".to_owned(),
        edit: EditOp::Replace {
            content: "hello".to_owned(),
        },
        decided_against: 1,
    };
    assert_eq!(edit_op.surface(), SurfaceId::Document("notes".to_owned()));
    assert_eq!(edit_op.item(), None);

    let review_op = SharedOp::Review {
        document: "notes".to_owned(),
        review: ReviewState::Approved,
        reviewed_revision: 1,
    };
    assert_eq!(review_op.surface(), SurfaceId::Document("notes".to_owned()));
}

#[test]
fn shared_decision_variants_and_constants() {
    assert_eq!(NOT_PERMITTED, "refused:not_permitted");
    assert_eq!(SURFACE_ACT_CHARGE.tool_calls, 1);

    let approved = SharedDecision::Approved {
        executed: true,
        outcome: "ok".to_owned(),
    };
    assert_ne!(approved, SharedDecision::Denied);
    assert_ne!(SharedDecision::Denied, SharedDecision::Expired);
}

#[test]
fn surface_delta_on_empty_work_surfaces_is_clean() {
    let surfaces = WorkSurfaces::new("world-shared-b83");
    let summary = surface_delta(&surfaces, None, 100);
    let json = serde_json::to_string(&summary).expect("serialize visitor summary");
    assert!(!json.is_empty());
}
