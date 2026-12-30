#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{
    DecideError, NOT_PERMITTED, OfferRefusal, SURFACE_ACT_CHARGE, SharedEditQueue, SharedOp,
    SpendCharger, SurfaceSpend, requesting_agents, surface_delta, surface_refusal_digests,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, SurfaceId, WorkSurfaces};

#[test]
fn shared_edit_queue_refuses_owner_offers_and_unknown_decisions() {
    let surfaces = WorkSurfaces::new("lobby");
    let registry = RoleRegistry::new("lobby");
    let mut queue = SharedEditQueue::new(300);

    let op = SharedOp::Create {
        board: "tasks".to_owned(),
        draft: ItemDraft {
            title: "Triage".to_owned(),
            ..ItemDraft::default()
        },
    };
    assert_eq!(op.surface(), SurfaceId::Board("tasks".to_owned()));
    assert_eq!(op.item(), None);
    assert!(!op.event_kind().is_empty());
    assert_eq!(NOT_PERMITTED, "refused:not_permitted");

    let owner = SurfaceActor::owner("owner-1");
    let err = queue
        .offer(&surfaces, &registry, "owner-1", &owner, op, 100)
        .unwrap_err();
    assert_eq!(err, OfferRefusal::NotAnAgent);
    assert!(!err.code().is_empty());

    assert_eq!(
        queue.deny(999, "owner-1", 101),
        Err(DecideError::NotPending)
    );
    assert!(queue.pending().is_empty());
    assert!(queue.resolutions().is_empty());
    assert!(queue.expire(500).is_empty());
}

#[test]
fn surface_spend_digests_and_delta_handle_empty_audit_cleanly() {
    let surfaces = WorkSurfaces::new("lobby");
    let registry = RoleRegistry::new("lobby");

    let _summary = surface_delta(&surfaces, None, 1_000);
    let digests = surface_refusal_digests(surfaces.events(), &registry, 0);
    assert!(digests.is_empty());

    let spend = SurfaceSpend::from_audit(surfaces.events(), &[], SURFACE_ACT_CHARGE);
    assert!(spend.charged.is_empty());
    assert!(requesting_agents(&[]).is_empty());

    let charger = SpendCharger::new();
    assert_eq!(charger.cursor(), 0);
}
