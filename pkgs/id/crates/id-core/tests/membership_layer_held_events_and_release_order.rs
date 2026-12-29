#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use id_core::membership::{AuthId, CausalEvent, Membership, Outcome, Role};
use p2panda_auth::Access;
use p2panda_auth::group::{GroupAction, GroupMember};
use p2panda_core::Hash;

fn id(n: u8) -> Hash {
    Hash::digest([n])
}

#[test]
fn held_events_wait_for_all_parents_and_release_in_cascade() {
    let mut layer = Membership::new();
    let g = id(10);
    let mid = id(11);
    let leaf = id(12);

    let leaf_ev = CausalEvent {
        id: leaf,
        after: vec![g, mid],
        role: Role::Auth {
            author: [1; 32],
            authorization_actor: None,
            group: Some(g),
            action: GroupAction::Add {
                member: GroupMember::Individual(AuthId::Key([2; 32])),
                access: Access::write(),
            },
        },
    };
    assert_eq!(
        layer.receive(leaf_ev.clone()).unwrap(),
        vec![(leaf, Outcome::Held(vec![g, mid]))]
    );
    assert!(layer.is_held(&leaf));
    assert_eq!(layer.held_len(), 1);
    assert_eq!(
        layer.receive(leaf_ev).unwrap(),
        vec![(leaf, Outcome::Duplicate)]
    );

    let mid_ev = CausalEvent {
        id: mid,
        after: vec![g],
        role: Role::Other,
    };
    assert_eq!(
        layer.receive(mid_ev).unwrap(),
        vec![(mid, Outcome::Held(vec![g]))]
    );
    assert_eq!(layer.held_len(), 2);

    let create_ev = CausalEvent {
        id: g,
        after: Vec::new(),
        role: Role::Auth {
            author: [1; 32],
            authorization_actor: None,
            group: None,
            action: GroupAction::Create {
                initial_members: vec![(
                    GroupMember::Individual(AuthId::Key([1; 32])),
                    Access::manage(),
                )],
            },
        },
    };
    let outcomes = layer.receive(create_ev).unwrap();
    assert_eq!(
        outcomes,
        vec![
            (g, Outcome::Applied),
            (mid, Outcome::Applied),
            (leaf, Outcome::Applied),
        ]
    );
    assert_eq!(layer.held_len(), 0);
    assert!(!layer.is_held(&leaf));
    assert_eq!(layer.members(g).len(), 2);
}
