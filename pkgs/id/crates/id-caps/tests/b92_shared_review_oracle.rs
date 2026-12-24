#![allow(clippy::unwrap_used, clippy::expect_used)]

use id_caps::role_config::RoleRegistry;
use id_caps::shared_review::{
    DecideError, OfferRefusal, SharedEditQueue, SharedOp, SpendCharger,
};
use id_caps::work_surfaces::{BoardDefinition, ItemDraft, SurfaceActor, WorkSurfaces};
use id_caps::agent_delegation::AgentId;

#[test]
fn offer_rejects_owner_actor_and_non_ceiling_refusal() {
    let mut surfaces = WorkSurfaces::new("w-shared");
    let mut reg = RoleRegistry::new("w-shared");
    reg.install_starters("owner", 1_000);
    let owner = SurfaceActor::owner("owner");
    surfaces
        .define_board(&owner, BoardDefinition::starter("tasks"), 1_000)
        .unwrap();

    let mut queue = SharedEditQueue::new(60);
    let op = SharedOp::Create {
        board: "tasks".to_owned(),
        draft: ItemDraft {
            title: "t1".to_owned(),
            ..ItemDraft::default()
        },
    };
    assert_eq!(
        queue
            .offer(&surfaces, &reg, "owner", &owner, op.clone(), 1_001)
            .unwrap_err(),
        OfferRefusal::NotAnAgent
    );

    let agent = SurfaceActor::agent(AgentId([1u8; 32]), "nonexistent-role");
    assert_eq!(
        queue
            .offer(&surfaces, &reg, "owner", &agent, op, 1_002)
            .unwrap_err(),
        OfferRefusal::QueueingOff
    );
}

#[test]
fn decide_returns_not_pending_for_unknown_request_id() {
    let mut queue = SharedEditQueue::new(60);
    assert_eq!(
        queue.deny(999, "owner", 1_000).unwrap_err(),
        DecideError::NotPending
    );
    assert!(queue.pending().is_empty());
    assert!(queue.resolutions().is_empty());
}

#[test]
fn spend_charger_starts_at_zero_cursor() {
    let charger = SpendCharger::new();
    assert_eq!(charger.cursor(), 0);
}
