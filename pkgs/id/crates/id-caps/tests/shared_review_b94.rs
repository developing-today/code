#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{
    DecideError, OfferRefusal, SURFACE_ACT_CHARGE, SharedEditQueue, SharedOp, SpendCharger,
    SurfaceSpend, requesting_agents, surface_delta, surface_refusal_digests,
};
use id_caps::work_surfaces::{ItemDraft, SurfaceActor, WorkSurfaces};

#[test]
fn queue_refuses_non_agent_offer_and_missing_request_deny() {
    let surfaces = WorkSurfaces::new("world-sr");
    let registry = RoleRegistry::new("world-sr");
    let mut queue = SharedEditQueue::new(3_600);
    let op = SharedOp::Create {
        board: "tasks".to_owned(),
        draft: ItemDraft {
            title: "demo".to_owned(),
            description: String::new(),
            priority: Default::default(),
            blocked_by: Default::default(),
            artifacts: Vec::new(),
        },
    };
    assert_eq!(
        queue.offer(
            &surfaces,
            &registry,
            "owner",
            &SurfaceActor::owner("owner"),
            op,
            100
        ),
        Err(OfferRefusal::NotAnAgent)
    );
    assert_eq!(queue.deny(99, "owner", 100), Err(DecideError::NotPending));
    assert!(queue.expire(5_000).is_empty());
}

#[test]
fn surface_spend_and_refusal_digests_on_empty_audit_are_zero() {
    let surfaces = WorkSurfaces::new("world-sr");
    let registry = RoleRegistry::new("world-sr");
    let spend = SurfaceSpend::from_audit(surfaces.events(), &[], SURFACE_ACT_CHARGE);
    assert_eq!(spend.agent("nobody").tool_calls, 0);
    assert_eq!(spend.role("scout").tool_calls, 0);

    let digests = surface_refusal_digests(surfaces.events(), &registry, 0);
    assert!(digests.is_empty());
    assert!(requesting_agents(&[]).is_empty());
}

#[test]
fn spend_charger_starts_at_zero_cursor_and_delta_summarizes_empty_window() {
    let charger = SpendCharger::new();
    assert_eq!(charger.cursor(), 0);
    let surfaces = WorkSurfaces::new("world-sr");
    let delta = surface_delta(&surfaces, None, 1_000);
    assert_eq!(delta.through, 1_000);
}
