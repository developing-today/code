#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::{AuthId, CausalEvent, Membership, Outcome, Refusal, Role};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;

fn id(n: u8) -> Hash {
    Hash::digest([n])
}

#[test]
fn unauthorized_add_produces_placeholder_and_descendant_succeeds() {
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
                            Access::read(),
                        ),
                    ],
                },
            },
        })
        .unwrap();

    // Reader [2; 32] tries to add [3; 32] — refused with placeholder.
    let bad = CausalEvent {
        id: id(2),
        after: vec![g],
        role: Role::Auth {
            author: [2; 32],
            authorization_actor: None,
            group: Some(g),
            action: GroupAction::Add {
                member: GroupMember::Individual(AuthId::Key([3; 32])),
                access: Access::write(),
            },
        },
    };
    let res = layer.receive(bad).unwrap();
    assert_eq!(res.len(), 1);
    assert_eq!(res[0].0, id(2));
    assert!(matches!(
        res[0].1,
        Outcome::Refused {
            reason: Refusal::Invalid(_),
            placeholder: true,
        }
    ));
    assert!(!layer.is_effective(&id(2)));

    // Manager [1; 32] builds directly on top of the refused event id(2).
    let follow_up = CausalEvent {
        id: id(3),
        after: vec![id(2)],
        role: Role::Auth {
            author: [1; 32],
            authorization_actor: None,
            group: Some(g),
            action: GroupAction::Add {
                member: GroupMember::Individual(AuthId::Key([4; 32])),
                access: Access::write(),
            },
        },
    };
    assert_eq!(
        layer.receive(follow_up).unwrap(),
        vec![(id(3), Outcome::Applied)]
    );
    assert!(layer.is_effective(&id(3)));
    let members = layer.members(g);
    assert!(members.iter().any(|(who, _)| *who == AuthId::Key([4; 32])));
    assert!(!members.iter().any(|(who, _)| *who == AuthId::Key([3; 32])));
}
