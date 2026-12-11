#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::{AuthId, CausalEvent, Membership, Outcome, Role};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_auth::traits::AuthorizationActor;
use p2panda_core::Hash;

fn id(n: u8) -> Hash {
    Hash::digest([n])
}

#[test]
fn non_manager_can_leave_and_verified_actor_can_add_member() {
    let mut layer = Membership::new();
    let g = id(1);

    layer
        .receive(CausalEvent {
            id: g,
            after: Vec::new(),
            role: Role::Auth {
                author: [1; 32],
                authorization_actor: None,
                group: None,
                action: GroupAction::Create {
                    initial_members: vec![
                        (
                            GroupMember::Individual(AuthId::Key([1; 32])),
                            Access::manage(),
                        ),
                        (
                            GroupMember::Individual(AuthId::Key([2; 32])),
                            Access::pull(),
                        ),
                    ],
                },
            },
        })
        .unwrap();

    // Non-manager [2; 32] leaves voluntarily.
    let leave = CausalEvent {
        id: id(2),
        after: vec![g],
        role: Role::Auth {
            author: [2; 32],
            authorization_actor: None,
            group: Some(g),
            action: GroupAction::Remove {
                member: GroupMember::Individual(AuthId::Key([2; 32])),
            },
        },
    };
    assert_eq!(
        layer.receive(leave).unwrap(),
        vec![(id(2), Outcome::Applied)]
    );
    assert!(layer.is_effective(&id(2)));
    assert!(!layer.is_member_at([2; 32], g, &[id(2)]).unwrap());

    // Delegated actor [9; 32] acting with AuthorizationActor::Verified adds [3; 32].
    let delegated_add = CausalEvent {
        id: id(3),
        after: vec![id(2)],
        role: Role::Auth {
            author: [9; 32],
            authorization_actor: Some(AuthorizationActor::Verified),
            group: Some(g),
            action: GroupAction::Add {
                member: GroupMember::Individual(AuthId::Key([3; 32])),
                access: Access::read(),
            },
        },
    };
    assert_eq!(
        layer.receive(delegated_add).unwrap(),
        vec![(id(3), Outcome::Applied)]
    );
    assert!(layer.is_effective(&id(3)));
    assert!(layer.is_member_at([3; 32], g, &[id(3)]).unwrap());

    // Delegated actor [9; 32] citing manager [1; 32] promotes [3; 32].
    let member_actor = CausalEvent {
        id: id(4),
        after: vec![id(3)],
        role: Role::Auth {
            author: [9; 32],
            authorization_actor: Some(AuthorizationActor::Member(AuthId::Key([1; 32]))),
            group: Some(g),
            action: GroupAction::Promote {
                member: GroupMember::Individual(AuthId::Key([3; 32])),
                access: Access::write(),
            },
        },
    };
    assert_eq!(
        layer.receive(member_actor).unwrap(),
        vec![(id(4), Outcome::Applied)]
    );
    assert!(layer.is_effective(&id(4)));
}
